import { Transport } from "../../ui/Transport";
import React, { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Asset, studioError } from "./model";
import { useWords } from "../../i18n/words";
import { Button } from "../../ui/Primitives";
import { api } from "../../lib/ipc";
import { PLATFORM } from "../../lib/platform";
import { applyResume, renewOnce, resumePoint, type LeaseState, type ResumePoint } from "../../ui/mediaLease";

/**
 * Where the app serves the files it plays. WebKitGTK never asks a custom scheme for media (WebKit
 * bug 146351), so on Linux the backend serves them on 127.0.0.1 and says where.
 */
const PLAY =
  (window as unknown as { __BOLADAO_PLAY__?: string }).__BOLADAO_PLAY__ ??
  (navigator.userAgent.includes("Windows") ? "http://boladaomedia.localhost/play/" : "boladaomedia://localhost/play/");

export function Playback({
  asset,
  mediaRef,
  audioIndex = 0,
  onLoadedMetadata,
  ...props
}: Omit<React.ComponentProps<typeof Transport>, "w"> & {
  audioIndex?: number;
  asset: Asset;
  mediaRef: React.RefObject<HTMLVideoElement | null>;
}) {
  const w = useWords();
  // "picture": the video plays but only its sound decodes here (HEVC, AV1 without support).
  const [state, setState] = useState<"normal" | "ask" | "picture" | "loading" | "proxy" | "failed">(
    audioIndex > 0 ? "loading" : "normal",
  );
  // The file's own authorization (renewed when it expires) and the one playing (it or a proxy).
  const [original, setOriginal] = useState(asset.token);
  const [token, set] = useState(asset.token);
  const isProxy = token !== original;
  const lease = useRef<LeaseState>({ renewedAt: null });
  // Why the compatible preview failed, in the backend's words (already translated).
  const [problem, setProblem] = useState("");
  const resume = useRef<ResumePoint | null>(null);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  /** A new authorization for the file after it expired (2 h without use); null when it is not that. */
  async function renew(): Promise<string | null> {
    const next = await renewOnce(
      lease.current,
      asset.path,
      (path) => invoke<Asset>("inspect_media", { path }),
      Date.now(),
    );
    if (next && !live.current) {
      void invoke("revoke_media", { token: next });
      return null;
    }
    if (next) setOriginal(next);
    return next;
  }

  useEffect(() => {
    if (state !== "loading") return;
    let active = true;
    void invoke<Asset>("compatible_media", { token: original, audioIndex })
      .then((a) => {
        if (!active) {
          void invoke("revoke_media", { token: a.token });
          return;
        }
        set(a.token);
        setState("proxy");
      })
      .catch(async (e) => {
        if (!active) return;
        // An expired authorization is renewed once; the new `original` runs this again.
        if (!(await renew()) && active) {
          setProblem(studioError(e).message);
          setState("failed");
        }
      });
    return () => {
      active = false;
    };
  }, [state, original, audioIndex]);
  // Playback revokes what it created: a renewed authorization and any proxy. The caller owns asset.token.
  useEffect(
    () => () => {
      if (original !== asset.token) void invoke("revoke_media", { token: original });
    },
    [original, asset.token],
  );
  useEffect(
    () => () => {
      if (token !== original && token !== asset.token) void invoke("revoke_media", { token });
    },
    [token, original, asset.token],
  );
  return (
    <>
      {!(audioIndex > 0 && !isProxy) && (
        <Transport
          key={token}
          {...props}
          w={w}
          mediaRef={mediaRef}
          audioOnly={!asset.video}
          silent={!asset.audio.length}
          // Lets the visualizer read the sound: `serve_media` allows the app's own page.
          crossOrigin={PLATFORM === "windows" ? "anonymous" : undefined}
          onError={() => {
            if (isProxy) return setState("failed");
            // Maybe the authorization expired: renew once and carry on where it stopped, silently.
            const v = mediaRef.current;
            const point = v ? resumePoint(v) : null;
            void renew().then((next) => {
              if (!live.current) return;
              if (!next) return setState("ask");
              resume.current = point;
              set(next);
            });
          }}
          onPicture={(shown) =>
            setState((s) => (!shown ? (isProxy ? "failed" : "picture") : s === "picture" ? "normal" : s === "failed" ? (isProxy ? "proxy" : "normal") : s))
          }
          onLoadedMetadata={(e) => {
            const point = resume.current;
            if (point) {
              resume.current = null;
              applyResume(e.currentTarget, point);
            }
            onLoadedMetadata?.(e);
          }}
          src={PLAY + token}
        />
      )}
      {state !== "normal" && (
        <div className="st-line" role="status">
          {state === "loading" ? (
            w("Preparando prévia local…", "Preparing local preview…", "Preparando vista previa local…")
          ) : state === "proxy" ? (
            w(
              "Prévia compatível · original preservado",
              "Compatible preview · original kept",
              "Vista previa compatible · original conservado",
            )
          ) : (
            <>
              <small>
                {state === "picture"
                  ? w(
                      "Aqui só o áudio deste vídeo toca.",
                      "Only this video's sound plays here.",
                      "Aquí solo se reproduce el audio de este video.",
                    )
                  : state === "failed"
                    ? problem ||
                      w(
                        "Não foi possível criar a prévia.",
                        "Couldn't create the preview.",
                        "No se pudo crear la vista previa.",
                      )
                    : w(
                        "O player não conseguiu reproduzir este formato.",
                        "This format can't be played here.",
                        "No se pudo reproducir este formato.",
                      )}
              </small>
              <Button
                size="sm"
                onClick={() => {
                  setProblem("");
                  setState("loading");
                }}
              >
                {state === "failed"
                  ? w("Tentar de novo", "Try again", "Reintentar")
                  : w("Criar prévia", "Create preview", "Crear vista previa")}
              </Button>
              <Button
                size="sm"
                onClick={() => void api.openFile(asset.path).catch(() => setState("failed"))}
              >
                {w("Abrir arquivo", "Open file", "Abrir archivo")}
              </Button>
            </>
          )}
        </div>
      )}
    </>
  );
}
