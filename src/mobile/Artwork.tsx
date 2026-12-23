import { useEffect, useRef, useState } from "react";
import { AlertCircle, Check, ImagePlus, X } from "lucide-react";
import { base, codeOf, failure, problem, type Problem } from "./api";
import { words } from "./words";
import { Slider } from "../ui/Slider";
import { mobileText } from "../i18n/mobile";

const edge = 800;
type Props = { lang: string; selected?: string; onChange: (id?: string) => void };
// Only the rendered square leaves the phone. The source and its metadata stay local.
export function Artwork({ lang, selected, onChange }: Props) {
  const w = words(lang);
  const pick = useRef<HTMLInputElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [image, show] = useState<ImageBitmap>();
  const [crop, adjust] = useState([100, 50, 50]);
  const [busy, lock] = useState(false);
  const [error, fail] = useState<boolean | Problem>(false);
  const latest = useRef(onChange);
  latest.current = onChange;
  const generation = useRef(0);
  useEffect(
    () => () => {
      generation.current++;
    },
    [],
  );
  useEffect(() => () => image?.close(), [image]);
  useEffect(() => {
    if (!image || !canvas.current) return;
    const ctx = canvas.current.getContext("2d");
    if (!ctx) return;
    const [zoom, x, y] = crop;
    const side = (Math.min(image.width, image.height) * 100) / zoom;
    ctx.fillStyle = "#111113";
    ctx.fillRect(0, 0, edge, edge);
    ctx.drawImage(
      image,
      ((image.width - side) * x) / 100,
      ((image.height - side) * y) / 100,
      side,
      side,
      0,
      0,
      edge,
      edge,
    );
  }, [image, crop]);
  async function choose(file: File) {
    const id = ++generation.current;
    fail(false);
    lock(true);
    try {
      if (!["image/png", "image/jpeg"].includes(file.type) || file.size > 20000000) throw Error();
      const next = await createImageBitmap(file);
      if (id !== generation.current) {
        next.close();
        return;
      }
      if (next.width * next.height > 36000000) {
        next.close();
        throw Error();
      }
      show(next);
      adjust([100, 50, 50]);
      latest.current();
    } catch {
      if (generation.current === id) fail(true);
    } finally {
      if (generation.current === id) lock(false);
    }
  }
  async function apply() {
    if (!canvas.current || busy) return;
    const id = ++generation.current;
    fail(false);
    lock(true);
    try {
      const jpg = await new Promise<Blob | null>((resolve) =>
        canvas.current!.toBlob(resolve, "image/jpeg", 0.91),
      );
      if (!jpg || jpg.size > 1500000 || generation.current !== id) throw Error();
      const response = await fetch(base + "/artwork", {
        method: "PUT",
        body: jpg,
        headers: { "X-Boladao": "1" },
      });
      if (!response.ok) throw await failure(response);
      const result = await response.json();
      if (generation.current === id) latest.current(result.id);
    } catch (error) {
      // Limit and disk errors from the computer have their own text; the rest keeps the format hint.
      const code = codeOf(error);
      if (generation.current === id) fail(code && code !== "invalid" ? problem(error) : true);
    } finally {
      if (generation.current === id) lock(false);
    }
  }
  return (
    <div className="phone-art">
      <input
        ref={pick}
        hidden
        type="file"
        accept="image/jpeg,image/png"
        onChange={(e) => {
          const file = e.target.files?.[0];
          e.target.value = "";
          if (file) void choose(file);
        }}
      />
      <div className="choice-row">
        <button disabled={busy} onClick={() => pick.current?.click()}>
          <ImagePlus size={16} />
          {w("Escolher capa", "Choose cover", "Elegir portada")}
        </button>
        {(image || selected) && (
          <button
            disabled={busy}
            aria-label={w("Remover capa", "Remove cover", "Quitar portada")}
            onClick={() => {
              show(undefined);
              fail(false);
              onChange();
            }}
          >
            <X size={16} />
          </button>
        )}
      </div>
      {image && (
        <>
          <canvas
            width={edge}
            height={edge}
            ref={canvas}
            aria-label={w("Recorte da capa", "Cover crop", "Recorte de portada")}
          />
          {[w("Ampliação", "Zoom", "Ampliación"), w("Horizontal", "Horizontal", "Horizontal"), w("Vertical", "Vertical", "Vertical")].map(
            (label, i) => (
              <div className="phone-art-row" key={label}>
                <span aria-hidden>{label}</span>
                <Slider
                  ariaLabel={label}
                  min={i ? 0 : 100}
                  max={i ? 100 : 300}
                  value={[crop[i]]}
                  disabled={busy}
                  onValueChange={([value]) => {
                    if (selected) onChange();
                    adjust((now) => now.map((n, j) => (j === i ? value : n)));
                  }}
                />
              </div>
            ),
          )}
          <button className="secondary" disabled={busy || !!selected} onClick={apply}>
            {selected ? (
              <>
                <Check size={15} />
                {w("Capa aplicada", "Cover applied", "Portada aplicada")}
              </>
            ) : busy ? (
              "…"
            ) : (
              w("Enviar recorte ao computador", "Send crop to the computer", "Enviar recorte al equipo")
            )}
          </button>
        </>
      )}
      {selected && !image && <small>{w("Capa aplicada", "Cover applied", "Portada aplicada")}</small>}
      {error && (
        <p role="alert" className="alert">
          <AlertCircle size={14} aria-hidden />
          <span>
            {error !== true
              ? mobileText(lang)(error.text)
              : w(
                  "Confira a conexão e use JPG ou PNG de até 20 MB.",
                  "Check the connection and choose a JPG or PNG image up to 20 MB.",
                  "Revisa la conexión y elige una imagen JPG o PNG de hasta 20 MB.",
                )}
          </span>
          {error !== true && (error.action === "chooseImage" || error.action === "chooseOtherImage") && (
            <button type="button" className="text-action" onClick={() => pick.current?.click()}>
              {mobileText(lang)(error.action)}
            </button>
          )}
        </p>
      )}
    </div>
  );
}
