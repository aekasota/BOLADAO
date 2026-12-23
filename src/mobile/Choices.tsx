import { DateField } from "../ui/DateField";
import { Artwork } from "./Artwork";
import { supportsArt } from "./order";
import React, { useState } from "react";
import { ChevronLeft, ChevronRight, Minus, Plus, Undo2, Redo2, ArrowUp, ArrowDown, Copy, X } from "lucide-react";
import { Disclosure } from "../ui/Disclosure";
import { Picker } from "./Picker";
import { MediaTimeline } from "../ui/MediaTimeline";
import { Transport } from "../ui/Transport";
import { base, codeOf, latest, number, request, sampleClip, Preview } from "./api";
import { mobileText } from "../i18n/mobile";
import { GIF_MAX_SECONDS, MAX_FORMATS, Options, Preset, formatName, formats, audioFormats, move, receiptKey } from "./order";
import { words } from "./words";
import { linkStart, combineMarks } from "../features/studio/linkRange";
import { sizeBytes } from "../features/studio/model";
type Props = {
  preview: Preview;
  others: Preview[];
  lang: string;
  link: string;
  format: string;
  audio: boolean;
  height: number;
  options: Options;
  update: (o: Options) => void;
  saved: Preset[];
  save: (v: Preset[]) => void;
  apply: (p: Preset) => void;
  entries: number[];
  select: (rows: number[]) => void;
  additional: string[];
  output: (v: string[]) => void;
};
const toggle = <T,>(arr: T[], v: T) => (arr.includes(v) ? arr.filter((x) => x !== v) : [...arr, v]);
const pairs = (values: string[]): [string, string][] => values.map((s) => [s, s]);
type Words = (pt: string, en: string, es: string) => string;
// SponsorBlock categories in the app language.
const sponsorCategories = (w: Words): [string, string][] => [
  ["sponsor", w("Patrocínio", "Sponsor", "Patrocinio")],
  ["intro", w("Abertura", "Intro", "Introducción")],
  ["outro", w("Encerramento", "Outro", "Cierre")],
  ["selfpromo", w("Autopromoção", "Self-promotion", "Autopromoción")],
  ["preview", w("Prévia e resumo", "Preview and recap", "Avance y resumen")],
  ["filler", w("Desvio de assunto", "Filler", "Relleno")],
  ["interaction", w("Pedido de interação", "Interaction reminder", "Recordatorio de interacción")],
  ["music_offtopic", w("Trecho sem música", "Non-music section", "Parte sin música")],
];
// Why a desktop preset can't run from the phone (SpecIssue codes).
const unavailable = (code: string, w: Words) =>
  code === "capability"
    ? w("indisponível neste computador", "not available on this computer", "no disponible en este equipo")
    : code === "extra_args"
      ? w("usa argumentos que o celular não envia", "uses arguments the phone can't send", "usa argumentos que el teléfono no envía")
      : code === "out_of_range"
        ? w("valores fora do limite", "values out of range", "valores fuera de rango")
        : code === "conflict"
          ? w("opções incompatíveis", "incompatible options", "opciones incompatibles")
          : w("indisponível", "unavailable", "no disponible");
// A section of options: the app's Disclosure, never a native <details>. Content stays mounted
// while closed, so what was typed survives.
function Group({ name, children }: { name: string; children: React.ReactNode }) {
  return (
    <Disclosure className="choice-group" summary={name}>
      {children}
    </Disclosure>
  );
}
function Switch({ text, value, set }: { text: string; value: boolean; set: (v: boolean) => void }) {
  return (
    <button className="choice-switch" role="switch" aria-checked={value} onClick={() => set(!value)}>
      <span>{text}</span>
      <i />
    </button>
  );
}
export function Choices({
  preview: p,
  others,
  lang,
  link,
  options: o,
  update,
  format,
  audio,
  height,
  entries,
  select,
  additional,
  output,
  saved,
  save,
  apply,
}: Props) {
  const w = words(lang),
    auto = w("Padrão", "Default", "Predeterminado"),
    off = w("Desligado", "Off", "Desactivado");
  const [custom, setCustom] = useState(""),
    [unit, setUnit] = useState("MB"),
    [alias, label] = useState("");
  const [date, setDate] = useState(""),
    [name, setName] = useState("");
  const followKey = React.useRef<{ body: string; id: string } | undefined>(undefined);
  const [follow, status] = useState<"sending" | "sent" | "error">();
  const [filter, search] = useState(""),
    [shorts, showShorts] = useState(true),
    [minimum, min] = useState(""),
    [page, go] = useState(0);
  const presets = [...(p.presets ?? []), ...saved];
  const set = (patch: Options) => update({ ...o, ...patch });
  const flag = (key: keyof Options, text: string, fallback = false) => (
    <Switch text={text} value={Boolean(o[key] ?? fallback)} set={(v) => set({ [key]: v })} />
  );
  const menu = (
    key: keyof Options,
    text: string,
    choices: [string, string][],
    fallback = "",
    numeric = false,
  ) => (
    <div className="choice-field">
      <span>{text}</span>
      <Picker
        label={text}
        value={String(o[key] ?? fallback)}
        choices={choices}
        change={(v) => set({ [key]: v ? (numeric ? +v : v) : undefined })}
      />
    </div>
  );
  const numbers = (key: keyof Options, text: string, values: number[], suffix = "", fallback = "") =>
    menu(
      key,
      text,
      // Decimal comma in PT and ES; a true minus sign on display.
      [[fallback, auto], ...values.map((v): [string, string] => [String(v), number(v, lang).replace("-", "\u2212") + suffix])],
      fallback,
      true,
    );
  const [start, fromIndex] = useState(""),
    [end, toIndex] = useState(""),
    [liveFilter, allowLive] = useState(false);
  const rows = (p.entries ?? []).filter(
    (v) =>
      v.title.toLocaleLowerCase().includes(filter.toLocaleLowerCase()) &&
      (liveFilter || !v.live) &&
      (!start || v.index >= Number(start)) &&
      (!end || v.index <= Number(end)) &&
      (shorts || !v.short) &&
      (!minimum || (v.duration ?? 0) >= +minimum),
  );
  const live = p.live || p.upcoming || p.entries?.some((e) => entries.includes(e.index) && e.live);
  const tags: [string, string][] = [
    ["title", w("Título", "Title", "Título")],
    ["artist", w("Artista", "Artist", "Artista")],
    ["album", w("Álbum", "Album", "Álbum")],
    ["album_artist", w("Artista do álbum", "Album artist", "Artista del álbum")],
    ["date", w("Ano", "Year", "Año")],
    ["track", w("Faixa", "Track", "Pista")],
    ["genre", w("Gênero", "Genre", "Género")],
  ];
  const strategy = o.at || date ? "later" : o.now ? "now" : "queue";
  const schedule = (v: string) => {
    setDate(v);
    const timestamp = Date.parse(v.trim().replace(" ", "T"));
    set({
      now: false,
      at:
        /^\d{4}-\d\d-\d\d \d\d:\d\d$/.test(v) && Number.isFinite(timestamp)
          ? Math.floor(timestamp / 1000)
          : -1,
    });
  };
  return (
    <div className="choices">
      {p.collection && (
        <Group
          name={
            w("Seleção", "Selection", "Selección") +
            " · " +
            (o.concat
              ? w("lista inteira", "whole list", "lista completa")
              : entries.length + " / " + (p.entries?.length ?? 0))
          }
        >
          {!others.length && (
            <Switch
              text={w("Juntar em um arquivo", "Join into one file", "Unir en un archivo")}
              value={!!o.concat}
              set={(concat) => set({ concat: concat || undefined })}
            />
          )}
          {o.concat ? (
            <small>
              {w(
                "A lista inteira vira um único arquivo, na ordem da lista.",
                "The whole list becomes a single file, in list order.",
                "Toda la lista se convierte en un solo archivo, en el orden de la lista.",
              )}
            </small>
          ) : (
            <>
            <input
              aria-label={w("Filtrar", "Filter", "Filtrar")}
              placeholder={w("Filtrar por título", "Filter by title", "Filtrar por título")}
              value={filter}
              onChange={(e) => {
                search(e.target.value);
                go(0);
              }}
            />
            <div className="choice-row">
              <input
                inputMode="numeric"
                aria-label={w("Do item", "From item", "Desde el elemento")}
                placeholder={w("De", "From", "Desde")}
                value={start}
                onChange={(e) => {
                  fromIndex(e.target.value.replace(/\D/g, ""));
                  go(0);
                }}
              />
              <input
                inputMode="numeric"
                aria-label={w("Até o item", "To item", "Hasta el elemento")}
                placeholder={w("Até", "To", "Hasta")}
                value={end}
                onChange={(e) => {
                  toIndex(e.target.value.replace(/\D/g, ""));
                  go(0);
                }}
              />
            </div>
            <Switch
              text={w("Mostrar transmissões", "Show live streams", "Mostrar transmisiones en vivo")}
              value={liveFilter}
              set={(v) => {
                allowLive(v);
                go(0);
              }}
            />
            <Switch
              text="Shorts"
              value={shorts}
              set={(v) => {
                showShorts(v);
                go(0);
              }}
            />
            <input
              inputMode="numeric"
              aria-label={w("Duração mínima em segundos", "Minimum duration in seconds", "Duración mínima en segundos")}
              placeholder={w("Duração mínima em segundos", "Minimum duration in seconds", "Duración mínima en segundos")}
              value={minimum}
              onChange={(e) => {
                min(e.target.value);
                go(0);
              }}
            />
            <div className="choice-row">
              <button disabled={rows.length > 100} onClick={() => select(rows.map((v) => v.index))}>
                {w("Filtrados", "Filtered", "Filtrados")}
              </button>
              <button onClick={() => select([])}>{w("Limpar", "Clear", "Limpiar")}</button>
              <button onClick={() => select([...entries].reverse())}>
                {w("Inverter", "Reverse", "Invertir")}
              </button>
            </div>
            <small>
              {rows.length} {w("após filtros", "after filters", "después de los filtros")} · {entries.length}/100{" "}
              {w("selecionados", "selected", "seleccionados")}
            </small>
            {rows.slice(page * 15, page * 15 + 15).map((v) => (
              <Switch
                key={v.index}
                text={v.index + " · " + v.title}
                value={entries.includes(v.index)}
                set={() => {
                  const list = toggle(entries, v.index);
                  if (list.length <= 100) select(list);
                }}
              />
            ))}
            {rows.length > 15 && (
              <div className="choice-row choice-pages">
                <button aria-label={w("Página anterior", "Previous page", "Página anterior")} disabled={!page} onClick={() => go(page - 1)}>
                  <ChevronLeft size={17} aria-hidden />
                </button>
                <code>
                  {page + 1} / {Math.ceil(rows.length / 15)}
                </code>
                <button
                  aria-label={w("Próxima página", "Next page", "Página siguiente")}
                  disabled={(page + 1) * 15 >= rows.length}
                  onClick={() => go(page + 1)}
                >
                  <ChevronRight size={17} aria-hidden />
                </button>
              </div>
            )}
            </>
          )}
          {!o.concat && flag("number", w("Numerar", "Number tracks", "Numerar"), true)}
          <small>
            {w(
              "Acompanhar usa o formato e os filtros atuais. Os itens novos ficam para revisão no computador.",
              "Following uses this format and these filters. New items wait for review on the computer.",
              "El seguimiento usa el formato y los filtros actuales. Los elementos nuevos esperan revisión en el equipo.",
            )}
          </small>
          <button
            className="request-follow secondary"
            disabled={(!!follow && follow !== "error") || !rows.some((r) => !r.live)}
            onClick={async () => {
              const {
                at,
                now,
                cuts,
                cut_names,
                join,
                tags,
                name,
                live,
                names,
                artwork,
                gif,
                frame,
                speech,
                ...options
              } = o;
              status("sending");
              try {
                const input = {
                  probe: p.id,
                  format,
                  height: audio ? null : height || null,
                  options: { ...options, destination: "computer" },
                  entries: [rows.find((r) => !r.live)!.index],
                  follow: { include: filter, minimum: Math.max(0, Math.floor(+minimum || 0)), shorts },
                };
                followKey.current = receiptKey(followKey.current, JSON.stringify(input));
                await request("/downloads", { ...input, request_id: followKey.current.id });
                status("sent");
              } catch (error) {
                status(codeOf(error) === "already_received" ? "sent" : "error");
              }
            }}
          >
            {follow === "sending"
              ? "…"
              : follow === "sent"
                ? w("Pedido enviado", "Request sent", "Solicitud enviada")
                : follow === "error"
                  ? w("Tentar de novo", "Try again", "Reintentar")
                  : w("Solicitar acompanhamento", "Ask to follow", "Solicitar seguimiento")}
          </button>
        </Group>
      )}
      {live &&
        menu(
          "live",
          w("Ao vivo", "Live", "En vivo"),
          p.upcoming
            ? [
                ["", auto],
                ["wait_for_premiere", w("Esperar a estreia começar", "Wait for the premiere to start", "Esperar a que empiece el estreno")],
              ]
            : [
                ["", auto],
                ["from_now", w("A partir de agora", "From now on", "Desde ahora")],
                ["from_start", w("Do início", "From start", "Desde el inicio")],
              ],
        )}
      <Group name={w("Mais opções", "More options", "Más opciones")}>
        <Group name={w("Formato e qualidade", "Format and quality", "Formato y calidad")}>
          <Picker
            label="Presets"
            value=""
            choices={[
              ["", "Presets"],
              ...presets.map((v, i): [string, string, boolean] => [
                String(i),
                v.unavailable ? v.name + " · " + unavailable(v.unavailable, w) : v.name,
                !!v.unavailable,
              ]),
            ]}
            change={(v) => {
              if (v !== "") {
                setCustom("");
                setDate("");
                apply(presets[+v]);
              }
            }}
          />
          <div className="choice-row">
            <input
              value={alias}
              aria-label={w("Nome do preset", "Preset name", "Nombre del preset")}
              maxLength={40}
              placeholder={w("Preset desta conexão", "Preset for this connection", "Preset de esta conexión")}
              onChange={(e) => label(e.target.value)}
            />
            <button
              disabled={!alias.trim() || saved.length >= 20}
              onClick={() => {
                const {
                  at,
                  now,
                  destination,
                  cuts,
                  cut_names,
                  precise,
                  join,
                  live,
                  name,
                  tags,
                  artwork,
                  names,
                  ...recipe
                } = o;
                save([...saved, { name: alias.trim(), format, height, options: recipe }]);
                label("");
              }}
            >
              {w("Salvar", "Save", "Guardar")}
            </button>
          </div>
          {["wav", "aiff"].includes(format) && (
            <>
              {menu(
                "bits",
                w("Profundidade", "Bit depth", "Profundidad"),
                [
                  ["s16", "16-bit"],
                  ["s24", "24-bit"],
                  // 32-bit float exists only in WAV.
                  ...(format === "wav" ? [["f32", "32-bit float"] as [string, string]] : []),
                ],
                "s24",
              )}
              {menu(
                "hz",
                w("Taxa de amostragem", "Sample rate", "Frecuencia de muestreo"),
                [
                  ["44100", w("44,1 kHz", "44.1 kHz", "44,1 kHz")],
                  ["48000", "48 kHz"],
                  ["96000", "96 kHz"],
                ],
                "48000",
                true,
              )}
            </>
          )}
          {!!p.languages?.length &&
            menu("language", w("Faixa", "Track", "Pista"), [["", auto], ...pairs(p.languages)])}
          <Group
            name={w("Outras saídas", "Additional outputs", "Otras salidas") + " · " + additional.length}
          >
            <div className="choice-chips" role="group" aria-label={w("Outras saídas", "Additional outputs", "Otras salidas")}>
              {formats
                .filter(([v]) => v !== format && (!p.audioOnly || audioFormats.some(([id]) => id === v)))
                .map(([id]) => {
                  const on = additional.includes(id);
                  return (
                    <button
                      key={id}
                      type="button"
                      aria-pressed={on}
                      // The main format counts: up to four per request.
                      disabled={!on && additional.length >= MAX_FORMATS - 1}
                      onClick={() => output(toggle(additional, id))}
                    >
                      {formatName(id, lang)}
                    </button>
                  );
                })}
            </div>
            <small>
              {w(
                "Até quatro formatos por pedido",
                "Up to four formats per request",
                "Hasta cuatro formatos por solicitud",
              )}
            </small>
          </Group>
        </Group>
        {!!p.duration && !live && !p.collection && (
          <Cuts probe={p.id} link={link} duration={p.duration} o={o} set={set} lang={lang} />
        )}
        <Group name={w("Som e imagem", "Sound and picture", "Sonido e imagen")}>
          {p.caps?.loudness &&
            numbers("loudness", w("Normalizar", "Normalize", "Normalizar"), [-14, -16, -23], "\u00a0LUFS")}
          {audio &&
            p.caps?.silence &&
            flag("trim", w("Cortar silêncio", "Trim silence", "Cortar silencio"))}
          {numbers("speed", w("Velocidade", "Speed", "Velocidad"), [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2], "×")}
          {p.caps?.pitch && numbers("pitch", w("Tom", "Pitch", "Tono"), [-6, -4, -2, -1, 1, 2, 4, 6])}
          {menu(
            "channels",
            w("Canais", "Channels", "Canales"),
            [
              ["", auto],
              ["1", "Mono"],
              ["2", w("Estéreo", "Stereo", "Estéreo")],
            ],
            "",
            true,
          )}
          {numbers("fade_in", w("Entrada gradual", "Fade in", "Entrada gradual"), [0.5, 1, 2, 3, 5], "\u00a0s")}
          {numbers("fade_out", w("Saída gradual", "Fade out", "Salida gradual"), [0.5, 1, 2, 3, 5], "\u00a0s")}
          {!audio && !live && (
            <>
              {numbers("scale", w("Altura", "Height", "Altura"), [360, 480, 720, 1080, 1440, 2160], "p")}
              {numbers("fps", "FPS", [24, 25, 30, 50, 60])}
              {flag("mute", w("Remover som", "Remove sound", "Quitar sonido"))}
              {!o.limit && format !== "webm" && (
                <>
                  {menu("codec", w("Recodificar", "Re-encode", "Recodificar"), [
                    ["", off],
                    ["h264", "H.264"],
                    ["hevc", "HEVC"],
                    ["av1", "AV1"],
                  ])}
                  {o.codec && (
                    <>
                      {menu(
                        "quality",
                        w("Qualidade", "Quality", "Calidad"),
                        [
                          ["high", w("Alta", "High", "Alta")],
                          ["medium", w("Média", "Medium", "Media")],
                          ["small", w("Compacto", "Small", "Compacto")],
                        ],
                        "high",
                      )}
                      {p.caps?.gpu && flag("gpu", w("Preferir GPU", "Prefer GPU", "Preferir GPU"))}
                    </>
                  )}
                </>
              )}
              {o.limit ? (
                <small>
                  {w(
                    "O limite gera MP4 em duas passagens.",
                    "Size limits use two-pass MP4.",
                    "El límite genera MP4 en dos pasadas.",
                  )}
                </small>
              ) : null}
              <div className="choice-field">
                <span>{w("Tamanho", "Size limit", "Tamaño")}</span>
                <Picker
                  label="MB"
                  value={o.limit ? String(o.limit) : ""}
                  change={(v) => {
                    setCustom("");
                    set({ limit: v ? +v : undefined });
                  }}
                  choices={[
                    ["", off],
                    ...[10, 16, 25, 50].map((n): [string, string] => [String(n * 1e6), n + " MB"]),
                    ...(custom && o.limit && ![10, 16, 25, 50].includes(o.limit / 1e6)
                      ? [[String(o.limit), custom + " " + unit] as [string, string]]
                      : []),
                  ]}
                />
              </div>
              <div className="choice-row">
                <input
                  inputMode="decimal"
                  aria-label={w("Tamanho personalizado", "Custom size", "Tamaño personalizado")}
                  value={custom}
                  placeholder={w("Personalizado", "Custom", "Personalizado")}
                  onChange={(e) => {
                    setCustom(e.target.value);
                    set({ limit: e.target.value ? (sizeBytes(e.target.value, unit) ?? 0) : undefined });
                  }}
                />
                <button
                  onClick={() => {
                    const u = unit === "MB" ? "GB" : "MB";
                    setUnit(u);
                    if (custom) set({ limit: sizeBytes(custom, u) ?? 0 });
                  }}
                >
                  {unit}
                </button>
              </div>
            </>
          )}
        </Group>
        {!live && (
          <Group name={w("Arquivos extras", "Additional files", "Archivos extra")}>
            {!audio && (
              <>
                {p.caps?.gif && flag("gif", "GIF · 480 px · 15 fps")}
                {o.gif && (
                  <small>
                    {w(
                      `Até ${GIF_MAX_SECONDS}\u00a0s por saída. Ajuste os trechos acima.`,
                      `Up to ${GIF_MAX_SECONDS}\u00a0s per output. Adjust the clips above.`,
                      `Hasta ${GIF_MAX_SECONDS}\u00a0s por salida. Ajusta los cortes arriba.`,
                    )}
                  </small>
                )}
                <Switch
                  text={w("Quadro PNG", "PNG frame", "Fotograma PNG")}
                  value={o.frame != null}
                  set={(v) => set({ frame: v ? 0 : undefined })}
                />
                {o.frame != null && (
                  <label>
                    {w("Segundo na saída", "Second in output", "Segundo en la salida")}
                    <input
                      inputMode="decimal"
                      key={String(o.frame)}
                      defaultValue={o.frame}
                      onBlur={(e) => {
                        const n = Number(e.target.value.replace(",", "."));
                        if (Number.isFinite(n) && n >= 0) set({ frame: n });
                        else e.target.value = String(o.frame);
                      }}
                    />
                  </label>
                )}
              </>
            )}
            {p.caps?.speech &&
              flag(
                "speech",
                w("Transcrever no computador · SRT", "Transcribe on the computer · SRT", "Transcribir en el equipo · SRT"),
              )}
            {o.speech && (
              <small>
                {w(
                  "O computador pode precisar baixar o modelo de transcrição (148 MB).",
                  "The computer may need to download the transcription model (148 MB).",
                  "El equipo puede necesitar descargar el modelo de transcripción (148 MB).",
                )}
              </small>
            )}
          </Group>
        )}
        <Group name={w("Legendas e capítulos", "Subtitles and chapters", "Subtítulos y capítulos")}>
          {menu(
            "subtitles",
            w("Legendas", "Subtitles", "Subtítulos"),
            [
              ["off", off],
              ["embed", w("Embutir", "Embed", "Incrustar")],
              ["sidecar_srt", "SRT"],
            ],
            "off",
          )}
          {!!p.subtitles?.length &&
            menu("subtitle", w("Idioma", "Language", "Idioma"), [
              ["", auto],
              ...pairs(Array.from(new Set(p.subtitles))),
            ])}
          {flag("automatic", w("Incluir automáticas", "Include auto-generated", "Incluir automáticos"))}
          {!audio &&
            p.caps?.burn &&
            flag("burn", w("Gravar na imagem", "Burn in subtitles", "Incrustar en la imagen"))}
          {flag("chapters", w("Embutir capítulos", "Embed chapters", "Incrustar capítulos"), true)}
          {flag("split", w("Dividir capítulos", "Split chapters", "Dividir capítulos"))}
          <Switch
            text={w(
              "Clipe musical · remover partes sem música",
              "Music video · remove non-music parts",
              "Videoclip · quitar partes sin música",
            )}
            value={o.sponsor === "remove" && o.categories?.length === 1 && o.categories[0] === "music_offtopic"}
            set={(on) =>
              set(on ? { sponsor: "remove", categories: ["music_offtopic"] } : { sponsor: "off", categories: undefined })
            }
          />
          {menu(
            "sponsor",
            "SponsorBlock",
            [
              ["off", off],
              ["mark", w("Marcar", "Mark", "Marcar")],
              ["remove", w("Remover", "Remove", "Quitar")],
            ],
            "off",
          )}
          {o.sponsor &&
            o.sponsor !== "off" &&
            sponsorCategories(w).map(([id, text]) => (
              <Switch
                key={id}
                text={text}
                value={(o.categories ?? ["sponsor"]).includes(id)}
                set={() => set({ categories: toggle(o.categories ?? ["sponsor"], id) })}
              />
            ))}
        </Group>
        <Group name={w("Nome e capa", "Name and cover", "Nombre y portada")}>
          <input
            placeholder={p.collection || others.length ? "{n} - {title}" : p.title}
            value={o.name ?? ""}
            maxLength={120}
            aria-label={w("Nome", "Name", "Nombre")}
            onChange={(e) => set({ name: e.target.value })}
          />
          {(p.collection || others.length > 0) && (
            <Group name={w("Nomes em lote", "Batch names", "Nombres en lote")}>
              <small>
                {w(
                  "Use {n} e {title} no padrão acima. Os nomes individuais são literais.",
                  "Use {n} and {title} above. Individual names are literal.",
                  "Usa {n} y {title} arriba. Los nombres individuales son literales.",
                )}
              </small>
              {(p.collection
                ? rows.slice(page * 15, page * 15 + 15).filter((v) => entries.includes(v.index))
                : [p, ...others].map((v, i) => ({ index: i + 1, title: v.title }))
              ).map((v) => (
                <input
                  key={v.index}
                  aria-label={v.index + " · " + v.title}
                  maxLength={112}
                  placeholder={v.index + " · " + v.title}
                  value={o.names?.[v.index] ?? ""}
                  onChange={(e) => {
                    const names = { ...o.names };
                    if (e.target.value) names[v.index] = e.target.value;
                    else delete names[v.index];
                    set({ names });
                  }}
                />
              ))}
            </Group>
          )}
          {supportsArt(format) && (
            <Artwork lang={lang} selected={o.artwork} onChange={(artwork) => set({ artwork })} />
          )}
          {flag("metadata", w("Metadados", "Metadata", "Metadatos"), true)}
          {audio && (
            <>
              {!o.artwork && flag("square", w("Capa quadrada", "Square cover", "Portada cuadrada"), true)}
              {flag(
                "parse",
                w("Separar artista e título", "Split artist and title", "Separar artista y título"),
                true,
              )}
              {flag("clean", w("Limpar título", "Clean title", "Limpiar título"), true)}
            </>
          )}
          {tags.map(([field, title]) => {
            const value = o.tags?.[field];
            return (
              <div key={field} className="choice-tag">
                <input
                  maxLength={160}
                  value={value ?? ""}
                  aria-label={title}
                  placeholder={title + (value === "" ? w(" · limpar", " · clear", " · borrar") : "")}
                  onChange={(e) => set({ tags: { ...o.tags, [field]: e.target.value } })}
                />
                <button
                  aria-label={title + " · " + w("Limpar", "Clear", "Borrar")}
                  onClick={() => set({ tags: { ...o.tags, [field]: "" } })}
                >
                  <Minus size={16} />
                </button>
                <button
                  disabled={value === undefined}
                  aria-label={title + " · " + w("Restaurar", "Restore", "Restaurar")}
                  onClick={() => {
                    const tags = { ...o.tags };
                    delete tags[field];
                    set({ tags });
                  }}
                >
                  <Undo2 size={16} />
                </button>
              </div>
            );
          })}
        </Group>
        <Group name={w("Destino e horário", "Destination and time", "Destino y hora")}>
          <Picker
            label={w("Destino", "Destination", "Destino")}
            value={o.destination === "computer" ? "computer" : "phone"}
            choices={[
              ["phone", w("Este celular", "This phone", "Este teléfono")],
              ["computer", w("Computador", "Computer", "Equipo")],
            ]}
            change={(v) => set({ destination: v === "phone" ? "phone" : "computer" })}
          />
          {o.destination !== "computer" && (
            <Switch
              text={w(
                "Manter uma cópia no computador",
                "Keep a copy on the computer",
                "Guardar una copia en el equipo",
              )}
              value={o.destination === "both"}
              set={(both) => set({ destination: both ? "both" : "phone" })}
            />
          )}
          {(!o.destination || o.destination === "phone") && (
            <small>
              {w(
                "Fica no computador por 24 h depois de pronto. Salve antes de desconectar; outra conexão não recebe o arquivo.",
                "Kept on the computer for 24 h once ready. Save it before disconnecting; another connection won't receive the file.",
                "Queda en el equipo durante 24 h cuando está listo. Guárdalo antes de desconectar; otra conexión no recibe el archivo.",
              )}
            </small>
          )}
          <Picker
            label={w("Fila", "Queue", "Cola")}
            value={strategy}
            choices={[
              ["queue", w("Fila", "Queue", "Cola")],
              ["now", w("Baixar agora", "Download now", "Descargar ahora")],
              ["later", w("Agendar", "Schedule", "Programar")],
            ]}
            change={(v) => {
              setDate("");
              set({ now: v === "now", at: v === "later" ? -1 : undefined });
            }}
          />
          {strategy === "later" && (
            <DateField
              w={w}
              value={date}
              allowClear={false}
              set={(value) => schedule(value.replace("T", " "))}
            />
          )}
        </Group>
      </Group>
    </div>
  );
}

type Range = [number, number];
function Cuts({
  probe,
  link,
  duration,
  o,
  set,
  lang,
}: {
  probe: string;
  link: string;
  duration: number;
  o: Options;
  set: (v: Options) => void;
  lang: string;
}) {
  const w = words(lang),
    cuts = o.cuts ?? [];
  const snapshot = { cuts, cut_names: cuts.map((_, i) => o.cut_names?.[i] ?? ""), join: !!o.join };
  const names = snapshot.cut_names;
  const [past, back] = useState<(typeof snapshot)[]>([]),
    [future, ahead] = useState<(typeof snapshot)[]>([]);
  const [clip, preview] = useState<{ id: string; start: number; audio: boolean }>(),
    [busy, wait] = useState(false),
    [error, fail] = useState<"busy" | "unavailable">();
  const [fresh] = useState(latest);
  // A sample that answers after the clips close is ignored too.
  React.useEffect(() => () => void fresh(), [fresh]);
  const player = React.useRef<HTMLVideoElement>(null);
  const [index,pick]=useState(0);
  const [zoom,magnify]=useState(1);
  const [cursor,moveCursor]=useState<number>();
  const focus=Math.max(0,Math.min(index,cuts.length-1));
  const current=cuts[focus];
  function seek(n:number){
    moveCursor(n);
    const el=player.current;
    if(el && clip && n>=clip.start && n<=clip.start+el.duration)el.currentTime=n-clip.start;
    else el?.pause();
  }
  const from = linkStart(link, duration) ?? 0;
  const merged = combineMarks(
    cuts.map(([a, b], i) => ({
      id: String(i),
      name: names[i],
      from: Math.round(a * 1e6),
      to: Math.round(b * 1e6),
    })),
  );
  function change(next: Range[], labels = names) {
    back([...past.slice(-30), snapshot]);
    ahead([]);
    set({ cuts: next, cut_names: next.map((_, i) => labels[i] ?? ""), join: !!o.join && next.length > 1 });
  }
  async function sample(start: number) {
    // Only the last sample asked for may change the player, the alert or the busy state.
    const mine = fresh();
    wait(true);
    fail(undefined);
    try {
      const next = await sampleClip(probe, start);
      if (mine()) preview(next);
    } catch (e) {
      // Still busy after the retries: the computer is busy, not the sample unavailable.
      if (mine()) fail(codeOf(e) === "busy" ? "busy" : "unavailable");
    } finally {
      if (mine()) wait(false);
    }
  }
  return (
    <Group name={w("Trechos", "Clips", "Cortes") + " · " + cuts.length}>
      {!!clip && (
        <Transport
          key={clip.id}
          mediaRef={player}
          w={w}
          audioOnly={clip.audio}
          offset={clip.start}
          onTimeUpdate={e=>{if(!e.currentTarget.paused)moveCursor(clip.start+e.currentTarget.currentTime)}}
          src={base + "/files/" + clip.id}
          preload="metadata"
        />
      )}
      {error && (
        <small role="alert">
          {error === "busy"
            ? mobileText(lang)("busy")
            : w("Amostra indisponível", "Sample unavailable", "Muestra no disponible")}
        </small>
      )}
      {current && duration>0 && <div className="phone-timeline">
        {cuts.length>1&&<Picker label={w("Editar trecho","Edit clip","Editar corte")} value={String(focus)}
          choices={cuts.map((_,i)=>[String(i),(i+1)+" · "+(names[i]||w("Trecho","Clip","Corte"))])}
          change={value=>{const n=Number(value);pick(n);seek(cuts[n][0])}}/>}
        <div className="choice-row">
          {[1,2,4].map(z=><button key={z} aria-pressed={z===zoom} onClick={()=>magnify(z)}>{z}×</button>)}
        </div>
        {current[0]>=0 && current[1]<=duration && current[1]>current[0] &&
          <MediaTimeline key={focus} spread player={player} zoom={zoom} w={w} position={cursor??current[0]} seek={seek}
            cut={{start:current[0],end:current[1],asset:{duration}}}
            save={patch=>{
              const next:Range=[patch.start??current[0],patch.end??current[1]];
              const rounded=next.map(n=>Math.round(n*1e6)/1e6) as Range;
              if(rounded[0]===current[0]&&rounded[1]===current[1])return;
              change(cuts.map((c,i)=>i===focus?rounded:c));
              seek(patch.start??patch.end??rounded[0]);
            }}/>}
      </div>}
      {cuts.map(([a, b], i) => (
        <div className="choice-cut" key={i}>
          {!o.join && (
            <input
              maxLength={112}
              aria-label={w("Nome do trecho", "Clip name", "Nombre del corte") + " " + (i + 1)}
              placeholder={w("Trecho", "Clip", "Corte") + " " + (i + 1)}
              value={names[i]}
              onChange={(e) =>
                change(
                  cuts,
                  names.map((name, k) => (k === i ? e.target.value : name)),
                )
              }
            />
          )}
          <div className="choice-row">
            {[a, b].map((v, j) => {
              const title = j ? w("Fim", "End", "Fin") : w("Início", "Start", "Inicio");
              const adjust = (n: number) =>
                change(cuts.map((row, k) => (k === i ? (j ? [a, n] : [n, b]) : row)));
              return (
                <div key={j}>
                  <small>{title} · s</small>
                  <input
                    aria-label={title + " " + (i + 1)}
                    inputMode="decimal"
                    key={v}
                    defaultValue={v}
                    onBlur={(e) => {
                      const next = Number(e.target.value.replace(",", "."));
                      if (Number.isFinite(next) && next !== v) adjust(next);
                      else e.target.value = String(v);
                    }}
                  />
                  {clip && (
                    <button
                      onClick={() =>
                        adjust(Math.round((clip.start + (player.current?.currentTime ?? 0)) * 1e6) / 1e6)
                      }
                    >
                      {w("Marcar", "Mark", "Marcar")}
                    </button>
                  )}
                </div>
              );
            })}
          </div>
          <div className="choice-row cut-actions">
            <button disabled={busy || a < 0 || a >= duration} onClick={() => {pick(i);moveCursor(a);void sample(a)}}>
              {busy ? "…" : w("Amostra", "Sample", "Muestra")}
            </button>
            <button
              aria-label={w("Subir", "Move up", "Subir")}
              disabled={!i}
              onClick={() => change(move(cuts, i, -1), move(names, i, -1))}
            >
              <ArrowUp size={16} />
            </button>
            <button
              aria-label={w("Descer", "Move down", "Bajar")}
              disabled={i === cuts.length - 1}
              onClick={() => change(move(cuts, i, 1), move(names, i, 1))}
            >
              <ArrowDown size={16} />
            </button>
            <button
              aria-label={w("Duplicar", "Duplicate", "Duplicar")}
              disabled={cuts.length >= 32}
              onClick={() => change([...cuts, [a, b]], [...names, names[i]])}
            >
              <Copy size={16} />
            </button>
            <button
              aria-label={w("Remover", "Remove", "Quitar")}
              onClick={() =>
                change(
                  cuts.filter((_, k) => k !== i),
                  names.filter((_, k) => k !== i),
                )
              }
            >
              <X size={16} />
            </button>
          </div>
        </div>
      ))}
      <div className="choice-row">
        <button
          disabled={cuts.length >= 32}
          onClick={() => change([...cuts, [from, Math.min(from + 30, duration)]])}
        >
          <Plus size={16} />
          {w("Trecho", "Clip", "Corte")}
        </button>
        <button
          disabled={!past.length}
          aria-label={w("Desfazer", "Undo", "Deshacer")}
          onClick={() => {
            set(past[past.length - 1]);
            back(past.slice(0, -1));
            ahead([snapshot, ...future]);
          }}
        >
          <Undo2 size={16} />
        </button>
        <button
          disabled={!future.length}
          aria-label={w("Refazer", "Redo", "Rehacer")}
          onClick={() => {
            set(future[0]);
            ahead(future.slice(1));
            back([...past, snapshot]);
          }}
        >
          <Redo2 size={16} />
        </button>
      </div>
      {merged.length < cuts.length && (
        <button
          className="secondary"
          onClick={() =>
            change(
              merged.map((m) => [m.from / 1e6, m.to / 1e6]),
              merged.map((m) => m.name),
            )
          }
        >
          {w("Mesclar sobreposições", "Merge overlaps", "Combinar superposiciones")}
        </button>
      )}
      {cuts.length > 1 && (
        <Switch
          text={w("Juntar em um arquivo", "Join into one file", "Unir en un archivo")}
          value={!!o.join}
          set={(join) => set({ join })}
        />
      )}
      {cuts.length > 0 && (
        <Switch
          text={w("Corte preciso", "Precise cut", "Corte preciso")}
          value={!!o.precise}
          set={(precise) => set({ precise })}
        />
      )}
    </Group>
  );
}
