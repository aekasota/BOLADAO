//! A link dragged from a browser onto the window, on Windows.
//!
//! wry's drop target takes files and refuses everything else, and the page never sees the drag. The
//! one here stands in front of it: files stay with wry, untouched, and only what wry refuses is read
//! as a link. The page gets the link where it gets files, which is how GTK delivers it on Linux
//! (see `droppedLinks`).
use std::cell::RefCell;

use tauri::{Emitter, WebviewWindow};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use windows::core::{implement, w, Interface, Ref, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, POINTL, TRUE};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
    CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetPropW, GetWindowThreadProcessId,
};

/// Where OLE keeps a window's drop target. Not documented: without it, `install` changes nothing.
const TARGET: PCWSTR = w!("OleDropTargetInterface");
/// Anything larger is not a link someone dragged.
const MAX_BYTES: usize = 64 * 1024;

/// Puts the link target in front of wry's. Main thread, after the window exists. If wry's target is
/// not found, everything stays as it was.
pub fn install(window: &WebviewWindow) {
    let Ok(parent) = window.hwnd() else { return };
    let mut children: Vec<HWND> = Vec::new();
    unsafe extern "system" fn collect(child: HWND, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(child) };
        TRUE
    }
    unsafe {
        let list = LPARAM(&raw mut children as isize);
        let _ = EnumChildWindows(Some(parent), Some(collect), list);
    }
    children.retain(|&child| !unsafe { GetPropW(child, TARGET) }.is_invalid());

    // Most of these windows belong to WebView2's process. Only on one of ours is the pointer sure
    // to be ours too, and wry's targets all do the same.
    let ours = |child: HWND| {
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(child, Some(&mut process)) };
        process == std::process::id()
    };
    let Some(&window_of_ours) = children.iter().find(|&&child| ours(child)) else {
        return;
    };
    let wry = unsafe { GetPropW(window_of_ours, TARGET) }.0;
    let Some(files) = (unsafe { IDropTarget::from_raw_borrowed(&wry) }).cloned() else {
        return;
    };

    // Sent from another task: a drag can arrive in the middle of a call the window is making.
    let (page, mut events) = unbounded_channel::<(&str, serde_json::Value)>();
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        while let Some((event, payload)) = events.recv().await {
            let _ = window.emit_to(window.label(), event, payload);
        }
    });
    let target: IDropTarget = LinkTarget {
        window: window_of_ours,
        files: files.clone(),
        links: RefCell::default(),
        page,
    }
    .into();
    for child in children {
        unsafe {
            if RevokeDragDrop(child).is_ok() && RegisterDragDrop(child, &target).is_err() {
                let _ = RegisterDragDrop(child, &files);
            }
        }
    }
}

#[implement(IDropTarget)]
struct LinkTarget {
    window: HWND,
    files: IDropTarget,
    /// The links over the window now; empty while the drag is wry's.
    links: RefCell<Vec<String>>,
    page: UnboundedSender<(&'static str, serde_json::Value)>,
}

impl LinkTarget {
    /// The same events and payload Tauri sends for files.
    fn tell(&self, event: &'static str, links: &[String], at: &POINTL) {
        let mut at = POINT { x: at.x, y: at.y };
        let _ = unsafe { ScreenToClient(self.window, &mut at) };
        let position = serde_json::json!({ "x": at.x, "y": at.y });
        let payload = serde_json::json!({ "paths": links, "position": position });
        let _ = self.page.send((event, payload));
    }
}

impl IDropTarget_Impl for LinkTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.links.take();
        let answer = answer(unsafe { *effect });
        unsafe { self.files.DragEnter(data.as_ref(), keys, *at, effect)? };
        if unsafe { *effect } != DROPEFFECT_NONE || answer == DROPEFFECT_NONE {
            return Ok(());
        }
        let Some(links) = data.as_ref().and_then(read) else {
            return Ok(());
        };
        self.tell("tauri://drag-enter", &links, at);
        self.links.replace(links);
        unsafe { *effect = answer };
        Ok(())
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        if self.links.borrow().is_empty() {
            return unsafe { self.files.DragOver(keys, *at, effect) };
        }
        unsafe { *effect = answer(*effect) };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if self.links.take().is_empty() {
            return unsafe { self.files.DragLeave() };
        }
        let _ = self.page.send(("tauri://drag-leave", ().into()));
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let links = self.links.take();
        if links.is_empty() {
            return unsafe { self.files.Drop(data.as_ref(), keys, *at, effect) };
        }
        self.tell("tauri://drag-drop", &links, at);
        unsafe { *effect = answer(*effect) };
        Ok(())
    }
}

/// Never "move": the program the link came from would delete it.
fn answer(allowed: DROPEFFECT) -> DROPEFFECT {
    [DROPEFFECT_COPY, DROPEFFECT_LINK]
        .into_iter()
        .find(|&effect| allowed.contains(effect))
        .unwrap_or(DROPEFFECT_NONE)
}

/// The links another program is offering, from the most exact format to the loosest.
fn read(data: &IDataObject) -> Option<Vec<String>> {
    let named = |name| unsafe { RegisterClipboardFormatW(name) } as u16;
    let address = || links(&utf16(&bytes(data, named(w!("UniformResourceLocatorW")))?)?);
    let list = || links(&uri_list(&bytes(data, named(w!("text/uri-list")))?)?);
    let text = || links(&utf16(&bytes(data, CF_UNICODETEXT.0)?)?);
    address().or_else(list).or_else(text)
}

/// A copy of what `data` holds in `format`, or nothing when it is missing or too large.
fn bytes(data: &IDataObject, format: u16) -> Option<Vec<u8>> {
    let format = FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    unsafe {
        let mut medium = data.GetData(&format).ok()?;
        let mut copy = None;
        if medium.tymed == format.tymed {
            let memory = medium.u.hGlobal;
            let (size, start) = (GlobalSize(memory), GlobalLock(memory));
            if !start.is_null() {
                if size <= MAX_BYTES {
                    copy = Some(std::slice::from_raw_parts(start as *const u8, size).to_vec());
                }
                let _ = GlobalUnlock(memory);
            }
        }
        ReleaseStgMedium(&mut medium);
        copy
    }
}

/// Text up to the terminator: the memory block may be larger than what it holds.
fn utf16(bytes: &[u8]) -> Option<String> {
    let (pairs, _) = bytes.as_chunks();
    let units = pairs.iter().map(|&pair| u16::from_le_bytes(pair));
    let units = units.take_while(|&unit| unit != 0);
    char::decode_utf16(units)
        .collect::<std::result::Result<_, _>>()
        .ok()
}

/// `text/uri-list`: UTF-8, one address per line, with comments.
fn uri_list(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes.split(|&byte| byte == 0).next()?).ok()?;
    let addresses: Vec<&str> = text.lines().filter(|line| !line.starts_with('#')).collect();
    Some(addresses.join("\n"))
}

/// Every line has to be a link: a sentence with an address in it is just text.
fn links(text: &str) -> Option<Vec<String>> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let links: Vec<String> = lines.map(link).collect::<Option<_>>()?;
    (!links.is_empty()).then_some(links)
}

fn link(line: &str) -> Option<String> {
    if line.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let url = url::Url::parse(line).ok()?;
    let scheme = url.scheme();
    let whole = line.get(scheme.len()..)?.starts_with("://");
    (whole && matches!(scheme, "http" | "https")).then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn a_link_arrives_exactly_as_the_browser_wrote_it() {
        for link in [
            "https://www.youtube.com/watch?v=WbnEjpLxj70&pp=ygUU%3D",
            "https://www.youtube.com/playlist?list=PLDuenO-5YkAl3UA9QmJWovTRDNPLjh7fC",
            "http://site.com/meu%20v%C3%ADdeo?a=%2526#t=10",
        ] {
            assert_eq!(links(link), Some(vec![link.to_string()]));
            assert_eq!(
                links(&format!("  {link}\r\n")),
                Some(vec![link.to_string()])
            );
        }
        assert_eq!(
            links("HTTPS://Site.com/vídeo"),
            Some(vec!["https://site.com/v%C3%ADdeo".to_string()])
        );
        assert_eq!(
            links("https://a.com/1\r\n\r\nhttps://b.com/2\n"),
            Some(vec!["https://a.com/1".into(), "https://b.com/2".into()])
        );
    }

    #[test]
    fn everything_else_is_refused() {
        for text in [
            "",
            " \r\n ",
            "um texto qualquer",
            "veja https://a.com/1",
            "https://a.com/1 é bom",
            "https://a.com/1\noutra linha",
            "www.youtube.com/watch?v=abc",
            "https://",
            "https:a.com",
            "http:/a.com",
            "https://a.com/\u{1b}[31m",
            "https://a.com/\u{0}b",
            "https://a.com/a\tb",
            "https://a.com/a\u{a0}b",
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "data:text/html,oi",
            "blob:https://a.com/1",
            "ftp://a.com/1",
            r"C:\Vídeos\https.mp4",
        ] {
            assert_eq!(links(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_memory_block_is_read_up_to_its_terminator() {
        let mut block = wide("https://a.com/é\0");
        block.extend([0xff, 0xff, 0x01]);
        assert_eq!(utf16(&block).as_deref(), Some("https://a.com/é"));
        assert_eq!(utf16(&[]).as_deref(), Some(""));
        assert_eq!(utf16(b"h").as_deref(), Some(""));
        // Half of a surrogate pair is not text.
        assert_eq!(utf16(&[0x3d, 0xd8, b'a', 0]), None);

        let list = b"# from the browser\r\nhttps://a.com/1\r\nhttps://b.com/2\r\n\0lixo";
        assert_eq!(
            uri_list(list).as_deref().and_then(links),
            Some(vec!["https://a.com/1".into(), "https://b.com/2".into()])
        );
        assert_eq!(
            uri_list(b"# only a comment").as_deref().and_then(links),
            None
        );
        assert_eq!(uri_list(&[0xff, 0xfe]), None);
        assert_eq!(uri_list(&[]).as_deref().and_then(links), None);
    }

    #[test]
    fn the_answer_is_never_move() {
        let move_only = DROPEFFECT(2);
        assert_eq!(answer(DROPEFFECT(7)), DROPEFFECT_COPY);
        assert_eq!(answer(DROPEFFECT_LINK | move_only), DROPEFFECT_LINK);
        assert_eq!(answer(move_only), DROPEFFECT_NONE);
        assert_eq!(answer(DROPEFFECT_NONE), DROPEFFECT_NONE);
    }
}
