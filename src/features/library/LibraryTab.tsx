// Biblioteca: search, the list (virtualized, memoized rows) and the details column. The row and
// the details live in LibraryRow.tsx and LibraryDetail.tsx; the rules in model.ts.
import { TagCopies } from "./TagCopies";
import { Windowed } from "../../ui/Windowed";
import { useWords } from "../../i18n/words";
import { openPhonePanel } from "../../app/phonePanel";
import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Search } from "../../ui/icons";
import { api, LibraryEntry, MediaMode, safeListen } from "../../lib/ipc";
import { useAppStore } from "../../stores/appStore";
import { Button, Segmented, StableLabel } from "../../ui/Primitives";
import { formatCount, useT } from "../../i18n";
import { LibraryRow } from "./LibraryRow";
import { LibraryDetail, SelectionDetail } from "./LibraryDetail";
import { isFresh, listState, mark as markItem, touchOpened, withLatest } from "./model";
import "./library.css";

/** Keeps the row being read where it is on screen while new ones come in on top. At the top of the list, they just show. */
function useHeldRow(list: React.RefObject<HTMLElement | null>, entries: LibraryEntry[]) {
  const held = useRef<{ id: string; top: number; scroller: HTMLElement } | null>(null);
  const hold = useCallback(() => {
    let scroller = list.current?.parentElement;
    while (scroller && !/auto|scroll/.test(getComputedStyle(scroller).overflowY)) scroller = scroller.parentElement;
    if (!scroller?.scrollTop) return;
    const edge = scroller.getBoundingClientRect().top;
    for (const row of list.current!.querySelectorAll<HTMLElement>("[data-library-id]")) {
      const { top, bottom } = row.getBoundingClientRect();
      if (bottom > edge) {
        held.current = { id: row.dataset.libraryId!, top, scroller };
        return;
      }
    }
  }, []);
  useLayoutEffect(() => {
    const at = held.current;
    if (!at) return;
    let left = at.scroller.scrollTop;
    const settle = () => {
      // Someone is scrolling: the list is theirs.
      if (at.scroller.scrollTop !== left) return;
      const row = list.current?.querySelector(`[data-library-id="${at.id}"]`);
      if (row) at.scroller.scrollTop += row.getBoundingClientRect().top - at.top;
      left = at.scroller.scrollTop;
    };
    settle();
    // The height of a new row is only known once it is drawn.
    let frame = requestAnimationFrame(() => {
      settle();
      frame = requestAnimationFrame(settle);
    });
    held.current = null;
    return () => cancelAnimationFrame(frame);
  }, [entries]);
  return hold;
}

/** Memoized: the app shell renders on every queue event; the Library does not need to. */
export const LibraryTab = React.memo(function LibraryTab() {
  const t = useT();
  const w=useWords(),gen=React.useRef(0);
  const [more,setMore]=useState(false),[error,fail]=useState("");
  const [loaded, setLoaded] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const setPendingUrlToLoad = useAppStore((s) => s.setPendingUrlToLoad);

  const [entries, setEntries] = useState<LibraryEntry[]>([]);
  const [search, setSearch] = useState("");
  const [modeFilter, setModeFilter] = useState<"all" | MediaMode>("all");
  const [opened,read]=useState<string[]>(()=>{try{return JSON.parse(localStorage.getItem("boladao.library.opened")||"[]")}catch{return []}});
  const openedSet = useMemo(() => new Set(opened), [opened]);
  const [tags,editTags]=useState<string[]>([]);
  // The selection is a Set: "Todos carregados" with thousands of items stays instant.
  const [multi,choose]=useState(false),[marked,setMarked]=useState<Set<string>>(()=>new Set());
  const paths = useMemo(() => [...new Set(entries.filter((e) => marked.has(e.id) && e.file_exists).map((e) => e.primary_path))], [entries, marked]);
  const anchor=useRef("");
  const entriesRef = useRef(entries);
  entriesRef.current = entries;
  const listRef = useRef<HTMLDivElement>(null);
  const holdRow = useHeldRow(listRef, entries);
  const toggle = useCallback((item: LibraryEntry, range = false) => {
    if (!item.file_exists) return;
    choose(true);
    setMarked((prev) => {
      const next = markItem(prev, entriesRef.current, anchor.current, item, range);
      anchor.current = next.anchor;
      return next.marked;
    });
  }, []);
  const issue=(e:LibraryEntry)=>e.file_exists?null:e.file_issue==="denied"?w("Sem permissão","Access denied","Sin permiso"):e.file_issue==="volume"?w("Unidade desconectada","Drive disconnected","Unidad desconectada"):e.file_issue==="offline"?w("Indisponível","Unavailable","No disponible"):t.library.missing;
  const [selected, setSelected] = useState<LibraryEntry | null>(null);
  useEffect(()=>{
    if(!selected?.file_exists)return;
    const share=(event:Event)=>{
      if(useAppStore.getState().activeTab!=="library")return;
      event.preventDefault();
      const panel=()=>openPhonePanel({ref:selected.id});
      void api.mobile("library",{id:selected.id,device:(event as CustomEvent<string>).detail}).then(panel,panel);
    };
    window.addEventListener("send-to-phone",share);
    return ()=>window.removeEventListener("send-to-phone",share);
  },[selected]);
  useEffect(()=>{if(!selected)return;
    read(old=>{const list=touchOpened(old,selected.id);localStorage.setItem("boladao.library.opened",JSON.stringify(list));return list});
  },[selected?.id]);

  const reload = async (append=false,advance=false) => {
    const n=++gen.current;
    let last=entries.at(-1);
    const list:LibraryEntry[]=[];
    if (append) setLoadingMore(true);
    try{
      do{
        const page=await api.queryLibrary({search:search.trim()||null,mode:modeFilter==="all"?null:modeFilter,
          cursor:append&&last?[Math.floor(Date.parse(last.created_at)/1000),last.id]:undefined});
        if(n!==gen.current)return;
        list.push(...page);setMore(page.length===100);
        last=page.at(-1);
        if(!advance||page.length<100||page.some(e=>e.file_exists))break;
      }while(last);
    }catch(e){if(n===gen.current){fail(String(e)||"unavailable");setLoaded(true)}return}
    finally{if(n===gen.current)setLoadingMore(false)}
    fail("");
    setLoaded(true);
    setEntries(prev=>append?[...prev,...list]:list);
    if(advance){const next=list.find(e=>e.file_exists);if(next)setSelected(next)}
    if (!append) setSelected(prev=>list.find(e=>e.id===prev?.id)??null);
  };

  useEffect(() => {
    gen.current++;setMarked(new Set());choose(false);
    const timer = setTimeout(reload, 120);
    return () => clearTimeout(timer);
  }, [search, modeFilter]);

  // A download that finishes shows up at once, without losing the scroll or the selection.
  useEffect(() => {
    let timer = 0;
    let live = true;
    const latest = async () => {
      const n = gen.current;
      const page = await api.queryLibrary({ search: search.trim() || null, mode: modeFilter === "all" ? null : modeFilter }).catch(() => null);
      if (!live || !page || n !== gen.current) return;
      holdRow();
      setEntries((prev) => withLatest(prev, page));
      setSelected((prev) => page.find((e) => e.id === prev?.id) ?? prev);
    };
    const soon = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(latest, 300);
    };
    // Loudness and waveform come later: measuring them never holds the end of the download.
    const listening = ["job:completed", "library:measured"].map((event) => safeListen(event, soon));
    return () => {
      live = false;
      window.clearTimeout(timer);
      for (const l of listening) void l.then((off) => off());
    };
  }, [search, modeFilter]);

  const multiRef = useRef(multi);
  multiRef.current = multi;
  const activate = useCallback((entry: LibraryEntry, e: React.MouseEvent | React.KeyboardEvent) => {
    if (multiRef.current || e.ctrlKey || e.metaKey || e.shiftKey) toggle(entry, e.shiftKey);
    else setSelected(entry);
  }, [toggle]);
  const state = listState({ loaded, error, count: entries.length, filtered: !!search.trim() || modeFilter !== "all" });
  const filtered = !!search.trim() || modeFilter !== "all";

  return (
    <div className="lib-tab">
      <div className="lib-grid">
        {/* Left Column: Search + Filters + History List */}
        <div className="lib-list-col" data-natal-clear="">
          <div className="op-panel lib-search">
            <div className="lib-search-field">
              <Search size={15} aria-hidden="true" />
              <input
                className="op-input"
                id="library-query"
                placeholder={t.library.searchPlaceholder}
                spellCheck={false}
                autoComplete="off"
                aria-label={t.library.searchPlaceholder}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape" && search) {
                    e.stopPropagation();
                    setSearch("");
                  }
                }}
              />
            </div>

            <Segmented<"all" | MediaMode>
              id="lib-filter-mode"
              label={w("Tipo", "Type", "Tipo")}
              value={modeFilter}
              onChange={setModeFilter}
              options={[
                { value: "all", label: t.library.filterAll },
                { value: "audio", label: t.library.filterAudio },
                { value: "video", label: t.library.filterVideo },
              ]}
            />
          </div>

          {tags.length>0&&<TagCopies paths={tags} close={()=>editTags([])}/>}
          {state === "list" && (
            <div className="lib-bar">
              <Button size="sm" variant="secondary" aria-pressed={multi} onClick={()=>{choose(!multi);setMarked(new Set())}}>
                <StableLabel options={[w("Selecionar","Select","Seleccionar"),w("Cancelar","Cancel","Cancelar")]} value={multi?w("Cancelar","Cancel","Cancelar"):w("Selecionar","Select","Seleccionar")}/>
              </Button>
              {multi && (
                <Button size="sm" variant="ghost" onClick={()=>setMarked(new Set(entries.filter(e=>e.file_exists).map(e=>e.id)))}>
                  {w("Todos carregados","All loaded","Todos cargados")}
                </Button>
              )}
              <span className="lib-count">
                {entries.length === 1 ? w("1 item", "1 item", "1 elemento") : w(`${formatCount(entries.length)} itens`, `${formatCount(entries.length)} items`, `${formatCount(entries.length)} elementos`)}
                {more ? "+" : ""}
              </span>
            </div>
          )}
          {state === "loading" && (
            <div className="lib-skeleton" aria-busy="true" aria-label={w("Carregando a Biblioteca", "Loading the Library", "Cargando la Biblioteca")}>
              <div className="op-skeleton" />
              <div className="op-skeleton" />
              <div className="op-skeleton" />
            </div>
          )}
          {state === "error" && (
            <div className="op-panel lib-state" data-tone="warn" role="alert">
              <strong>{w("Não deu para abrir a Biblioteca.", "Couldn't open the Library.", "No se pudo abrir la Biblioteca.")}</strong>
              <span>{w("Seus arquivos continuam no disco. Tente de novo em instantes.", "Your files are still on disk. Try again in a moment.", "Tus archivos siguen en el disco. Reintenta en un momento.")}</span>
              <Button size="sm" variant="secondary" onClick={() => void reload()}>
                {w("Tentar de novo", "Try again", "Reintentar")}
              </Button>
            </div>
          )}
          {state === "empty" && (
            <div className="op-panel lib-state">
              <strong>{t.library.empty}</strong>
              <span>{w("O que você baixar aparece aqui, pronto para tocar e reaproveitar.", "What you download shows up here, ready to play and reuse.", "Lo que descargues aparece aquí, listo para reproducir y reutilizar.")}</span>
              <Button size="sm" variant="primary" onClick={() => setActiveTab("download")}>
                {w("Ir para Baixar", "Go to Download", "Ir a Descargar")}
              </Button>
            </div>
          )}
          {state === "none" && (
            <div className="op-panel lib-state">
              <strong>
                {search.trim()
                  ? w(`Nada encontrado para “${search.trim()}”.`, `Nothing found for “${search.trim()}”.`, `No se encontró nada para “${search.trim()}”.`)
                  : w("Nada deste tipo na Biblioteca.", "Nothing of this type in the Library.", "Nada de este tipo en la Biblioteca.")}
              </strong>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  setSearch("");
                  setModeFilter("all");
                }}
              >
                {w("Mostrar tudo", "Show everything", "Mostrar todo")}
              </Button>
            </div>
          )}
          {state === "list" && (
            <div ref={listRef} role="listbox" aria-multiselectable={multi || undefined} aria-label={t.app.tabs.library} className="lib-list">
              <Windowed items={entries} rowKey={e=>e.id} estimate={88} gap={8}>
                {(entry) => (
                  <LibraryRow
                    entry={entry}
                    selected={multi ? marked.has(entry.id) : selected?.id === entry.id}
                    multi={multi}
                    fresh={isFresh(entry, openedSet)}
                    issue={issue(entry)}
                    onActivate={activate}
                    onToggle={toggle}
                  />
                )}
              </Windowed>
              {more && (
                <Button className="lib-more" size="sm" variant="secondary" disabled={loadingMore} onClick={() => void reload(true)}>
                  <StableLabel options={[w("Carregar mais","Load more","Cargar más"), w("Carregando…","Loading…","Cargando…")]} value={loadingMore ? w("Carregando…","Loading…","Cargando…") : w("Carregar mais","Load more","Cargar más")} />
                </Button>
              )}
              {error && entries.length > 0 && (
                <small className="lib-detail-error" role="alert">
                  {w("Não deu para carregar mais itens. Tente de novo.", "Couldn't load more items. Try again.", "No se pudieron cargar más elementos. Reintenta.")}
                </small>
              )}
            </div>
          )}
        </div>

        {/* Right Column: the chosen item (or the selection), always the same width */}
        {multi ? (
          <SelectionDetail count={marked.size} paths={paths} onTags={() => editTags(paths)} onClear={() => setMarked(new Set())} />
        ) : selected ? (
          <LibraryDetail
            key={selected.id}
            entry={selected}
            issue={issue(selected)}
            entries={entries}
            more={more}
            select={setSelected}
            nextPage={() => void reload(true, true)}
            onTags={editTags}
            onDownload={(url) => {
              setPendingUrlToLoad(url);
              setActiveTab("download");
            }}
            onRemoved={(id) => {
              // Taken out where it is: the list keeps its pages and its scroll.
              setEntries((prev) => prev.filter((e) => e.id !== id));
              setSelected(null);
            }}
            onChanged={() => reload()}
            onUpdated={(updated) => {
              setSelected(updated);
              setEntries((prev) => prev.map((x) => (x.id === updated.id ? updated : x)));
            }}
          />
        ) : state === "list" ? (
          <div className="op-panel lib-detail lib-detail-placeholder">
            {w("Escolha um item para ver os detalhes.", "Choose an item to see its details.", "Elige un elemento para ver los detalles.")}
          </div>
        ) : (
          <div aria-hidden="true" />
        )}
      </div>
    </div>
  );
});
