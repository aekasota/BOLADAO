import React, { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ImagePlus, RotateCcw, X } from "../../ui/icons";
import { useWords } from "../../i18n/words";
import { Button, Slider, Tooltip } from "../../ui/Primitives";
import { emptyTags } from "./metadataModel";
export function Metadata({
  tags,
  change,
  reset,
  originals = [],
}: {
  originals?: Record<string, string>[];
  reset?: () => void;
  tags: typeof emptyTags;
  /** `group` joins the keystrokes of one field (or one slider drag) into a single undo step. */
  change: (p: Partial<typeof emptyTags>, group?: string) => void;
}) {
  const w = useWords();
  const [image, show] = useState(""),
    [error, fail] = useState(false);
  const crop = tags.crop ?? [100, 50, 50];
  useEffect(() => {
    let alive = true,
      url = "";
    show("");
    fail(false);
    if (tags.cover)
      void invoke<ArrayBuffer>("cover_preview", { path: tags.cover })
        .then((buffer) => {
          if (!alive) return;
          url = URL.createObjectURL(
            new Blob([buffer], { type: /png$/i.test(tags.cover!) ? "image/png" : "image/jpeg" }),
          );
          show(url);
        })
        .catch(() => {
          if (alive) fail(true);
        });
    return () => {
      alive = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [tags.cover]);
  function source(key: string) {
    const values = new Set(originals.map((v) => v[key] || ""));
    return values.size > 1
      ? w("Valores mistos", "Mixed values", "Valores mixtos")
      : Array.from(values)[0] || w("Manter", "Keep", "Conservar");
  }
  const dbKey = (k: string) => (k === "year" ? "date" : k);
  const cleared = (k: string) => tags.clear_tags?.includes(dbKey(k));
  const kept = (k: string) => (tags.clear_tags || []).filter((x) => x !== dbKey(k));

  const names = w(
    "Título|Artista|Artista do álbum|Álbum|Ano|Gênero|Faixa",
    "Title|Artist|Album artist|Album|Year|Genre|Track",
    "Título|Artista|Artista del álbum|Álbum|Año|Género|Pista",
  ).split("|");
  return (
    <div className="meta-form">
      <div className="st-pair">
        {(["title", "artist", "album_artist", "album", "year", "genre", "track"] as const).map((k, i) => (
          <label key={k}>
            {names[i]}
            <span className="meta-input">
              <Tooltip content={source(dbKey(k))}>
                <input
                  className="st-input"
                  maxLength={120}
                  spellCheck={false}
                  autoCorrect="off"
                  value={tags[k]}
                  placeholder={cleared(k) ? w("Limpar", "Clear", "Borrar") : source(dbKey(k))}
                  onChange={(e) => change({ [k]: e.target.value, clear_tags: kept(k) }, "tag:" + k)}
                />
              </Tooltip>
              {/* A toggle: the name stays "Remove tag · Title" and aria-pressed says whether it is removed;
                  the tooltip names what a click does now. */}
              <Tooltip
                content={
                  cleared(k)
                    ? w("Manter a tag", "Keep the tag", "Conservar la etiqueta")
                    : w("Remover tag", "Remove tag", "Quitar etiqueta")
                }
              >
                <button
                  type="button"
                  aria-label={w("Remover tag", "Remove tag", "Quitar etiqueta") + " · " + names[i]}
                  aria-pressed={!!cleared(k)}
                  onClick={() => change({ [k]: "", clear_tags: cleared(k) ? kept(k) : [...kept(k), dbKey(k)] })}
                >
                  {cleared(k) ? <RotateCcw size={12} /> : <X size={12} />}
                </button>
              </Tooltip>
            </span>
          </label>
        ))}
      </div>
      <div className="st-line">
        <Button
          variant="secondary"
          size="sm"
          onClick={async () => {
            const cover = await open({
              filters: [{ name: "JPG / PNG", extensions: ["jpg", "jpeg", "png"] }],
            });
            if (cover) change({ cover, crop: null });
          }}
        >
          <ImagePlus size={14} />
          {w("Capa quadrada", "Square cover", "Portada cuadrada")}
        </Button>
        <Button variant="ghost" size="sm" onClick={reset ?? (() => change(emptyTags))}>
          <RotateCcw size={13} />
          {w("Restaurar", "Reset", "Restablecer")}
        </Button>
      </div>
      {image && (
        <div className="cover-editor">
          <div
            className="cover-image"
            style={{
              backgroundImage: "url(" + image + ")",
              backgroundPosition: crop[1] + "% " + crop[2] + "%",
              backgroundSize: "cover",
            }}
          >
            <img
              alt={w("Capa", "Cover", "Portada")}
              src={image}
              style={{
                transform: "scale(" + crop[0] / 100 + ")",
                transformOrigin: crop[1] + "% " + crop[2] + "%",
                objectPosition: crop[1] + "% " + crop[2] + "%",
              }}
            />
          </div>
          <div>
            {[w("Ampliação", "Zoom", "Ampliación"), "X", "Y"].map((name, i) => (
              <div className="cover-row" key={i}>
                <span>{name}</span>
                <Slider
                  ariaLabel={name}
                  min={i ? 0 : 100}
                  max={i ? 100 : 300}
                  value={[crop[i]]}
                  onValueChange={([v]) => {
                    const next: [number, number, number] = [...crop];
                    next[i] = v;
                    change({ crop: next }, "crop");
                  }}
                />
              </div>
            ))}
          </div>
        </div>
      )}
      {error && (
        <small role="alert">
          {w(
            "Escolha uma imagem JPG ou PNG de até 20 MB e 36 MP.",
            "Choose a JPG or PNG image up to 20 MB and 36 MP.",
            "Elige una imagen JPG o PNG de hasta 20 MB y 36 MP.",
          )}
        </small>
      )}
      {tags.cover && (
        <Button size="sm" variant="ghost" onClick={() => change({ cover: null, crop: null })}>
          {w("Remover capa", "Remove cover", "Quitar portada")}
        </Button>
      )}
      {tags.cover && <small>{tags.cover.split(/[\\/]/).pop()} · MP3 / FLAC / M4A / MP4</small>}
    </div>
  );
}
