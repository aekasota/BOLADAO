import React, { Suspense, useEffect, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { ChevronDown, FolderOpen, Smartphone, X } from "../../ui/icons";
import { Button, StableLabel } from "../../ui/Primitives";
import { isTauriRuntime } from "../../lib/ipc";
import { useAppStore } from "../../stores/appStore";
import { connectedPhones, phoneBySession, preferredPhone, rememberPhone, useMobile } from "../../stores/mobileStore";
import { ShareSelection } from "../../app/ShareSelection";
import { PhoneMenu } from "../../app/MobileChip";
import { useWords } from "../../i18n/words";
import { useT } from "../../i18n";
import { droppedLinks } from "./model";
import { addToStudio, editable, launchStudio, pick, STUDIO_OPEN, type StudioEvent } from "./launch";
import "./studio.css";

// The editor (player, ruler, outputs, metadata) is its own chunk, loaded the first time it opens.
// This host stays light and always mounted: it listens for "open" and for files dropped on the window.
const Editor = React.lazy(() => import("./Editor").then((m) => ({ default: m.Editor })));

export function Studio() {
  const w = useWords();
  const t = useT().phones;
  const phones = useMobile(connectedPhones);
  const [offer, setOffer] = useState<{ device: string; paths: string[] }>();
  const target = useMobile((s) => phoneBySession(s, offer?.device));
  // "open": a drop opens the Workshop; "add": the Workshop is open and a drop adds to it.
  const [dragging, drag] = useState<"open" | "add" | false>(false);
  // The offer goes with its phone: if that one disconnects, the files stay on the computer.
  useEffect(() => {
    if (offer && !target) setOffer(undefined);
  }, [offer, target]);
  const [paths, setPaths] = useState<string[] | null>(null);
  const opened = useRef(false);
  opened.current = !!paths;
  useEffect(() => {
    const show = async (e: Event) => {
      const given = (e as StudioEvent).detail;
      // With the Workshop open, more files join it instead of replacing the edit in progress.
      if (opened.current) {
        if (given?.length) addToStudio(given);
        return;
      }
      const files = given || (await pick());
      if (files?.length) setPaths(files);
    };
    window.addEventListener(STUDIO_OPEN, show);
    // A thumbnail or a selected text of the app itself, dragged over it, is not a link from outside.
    // Decided when the drag comes in: the page hears of its end before it hears of the drop.
    let own = false;
    let inside = false;
    const mark = (e: Event) => void (own = e.type === "dragstart");
    const marks = ["dragstart", "dragend", "pointermove"];
    for (const type of marks) window.addEventListener(type, mark);
    const detach = isTauriRuntime()
      ? getCurrentWebviewWindow().onDragDropEvent(({ payload }) => {
          if (payload.type === "over") return;
          if (payload.type === "enter") inside = own;
          const studio = document.querySelector(".st-modal[data-studio]");
          // Another window on top (a confirmation, the phone panel, the link editor) keeps the drop.
          const foreign = Array.from(document.querySelectorAll('[role="dialog"]')).some((d) => d !== studio);
          const links = payload.type === "leave" ? null : droppedLinks(payload.paths);
          const lands = !!links && !studio && !foreign && !inside;
          // The background opens up for a link, and only for one that can land.
          useAppStore.getState().setDragOverActive(lands && payload.type === "enter");
          if (links) {
            if (payload.type !== "drop" || !lands) return;
            useAppStore.getState().setActiveTab("download");
            useAppStore.getState().setPendingUrlToLoad(links);
            return;
          }
          drag(payload.type === "enter" && !foreign ? (studio ? "add" : "open") : false);
          if (payload.type !== "drop" || !payload.paths.length || foreign) return;
          const list = Array.from(new Set(payload.paths));
          if (studio) {
            addToStudio(list);
            return;
          }
          // With phones connected, the drop offers to send; with several, to the one picked last.
          const current = preferredPhone(useMobile.getState());
          if (current) setOffer({ device: current.device, paths: list });
          else launchStudio(list);
        })
      : null;
    return () => {
      window.removeEventListener(STUDIO_OPEN, show);
      for (const type of marks) window.removeEventListener(type, mark);
      void detach?.then((f) => f());
    };
  }, []);
  // Drawn over the Workshop, never in its place: the edit in progress stays mounted.
  const overlay = dragging && (
    <div className="st-drop" role="status">
      <FolderOpen size={20} />
      {dragging === "add"
        ? w("Solte para adicionar à Oficina", "Drop to add to the Workshop", "Suelta para añadir al Taller")
        : phones.length
          ? w(
              "Solte para editar ou enviar ao celular",
              "Drop to edit or send to your phone",
              "Suelta para editar o enviar al teléfono",
            )
          : w("Solte para abrir na Oficina", "Drop to open in the Workshop", "Suelta para abrir en el Taller")}
    </div>
  );
  if (!paths && overlay) return overlay;
  if (offer && target)
    return (
      <Dialog.Root
        open
        onOpenChange={(v) => {
          if (!v) setOffer(undefined);
        }}
      >
        <Dialog.Portal>
          <Dialog.Overlay className="st-dim" />
          <Dialog.Content aria-describedby={undefined} className="op-panel st-modal st-share">
            <header>
              <Dialog.Title className="font-display">
                {w("Arquivos selecionados", "Selected files", "Archivos seleccionados")}
              </Dialog.Title>
              <Dialog.Close asChild>
                <Button size="sm" variant="ghost" aria-label={w("Fechar", "Close", "Cerrar")}>
                  <X size={15} />
                </Button>
              </Dialog.Close>
            </header>
            {phones.length > 1 && (
              <div className="phone-pick-line">
                <span>{t.sendTo}</span>
                <PhoneMenu
                  kind="select"
                  phones={phones}
                  value={target.device}
                  label={t.pick}
                  away={t.away}
                  pick={(device) => {
                    rememberPhone(device);
                    setOffer({ ...offer, device });
                  }}
                >
                  <Button size="sm" className="phone-pick-trigger" aria-label={t.pickAria(target.name)}>
                    <Smartphone size={13} aria-hidden />
                    <StableLabel options={phones.map((p) => p.name)} value={target.name} />
                    <ChevronDown className="phone-pick-chevron" size={13} aria-hidden />
                  </Button>
                </PhoneMenu>
              </div>
            )}
            <ShareSelection
              device={target.device}
              paths={offer.paths}
              select={(files) => setOffer(files.length ? { device: target.device, paths: files } : undefined)}
              edit={
                offer.paths.some(editable)
                  ? () => {
                      setOffer(undefined);
                      launchStudio(offer.paths.filter(editable));
                    }
                  : undefined
              }
            />
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    );
  return (
    <>
      {paths && (
        <Suspense fallback={null}>
          <Editor key={paths.join("|")} paths={paths} close={() => setPaths(null)} />
        </Suspense>
      )}
      {overlay}
    </>
  );
}
