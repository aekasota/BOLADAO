import React from "react";
import { Clock, Film, Music } from "../../ui/icons";
import type { AudioFormat, DownloadSpec, MediaMode, ProbeResult, VideoProfile, WavBitDepth } from "../../lib/ipc";
import { formatDecimal, LOCALE, useLang, useT } from "../../i18n";
import { Button, Chip, Segmented } from "../../ui/Primitives";
import { useWords } from "../../i18n/words";
import { type CodecWarning, languageName, uniqueResolutions } from "./model";

type SetSpec = React.Dispatch<React.SetStateAction<DownloadSpec>>;

/** One row of the options form: a label and its chips (or any control). */
export function Field({ label, children }: { label: React.ReactNode; children: React.ReactNode }) {
  return (
    <>
      <span className="dl-label">{label}</span>
      <div className="dl-chips">{children}</div>
    </>
  );
}

const kHz = (hz: number) => (hz % 1000 === 0 ? hz / 1000 : formatDecimal(hz / 1000, 1)) + "\u00a0kHz";

/** Mode, format and quality: the choices most people make, always visible after the analysis. */
export const FormatChoices = React.memo(function FormatChoices({ spec, setSpec, probe, onMode, warning, note }: {
  spec: DownloadSpec;
  setSpec: SetSpec;
  probe: ProbeResult;
  onMode: (mode: MediaMode) => void;
  warning: CodecWarning | null;
  note: string | null;
}) {
  const t = useT();
  const w = useWords();
  const locale = LOCALE[useLang()];
  const set = (patch: Partial<DownloadSpec>) => setSpec((prev) => ({ ...prev, ...patch }));
  const chip = (active: boolean, onClick: () => void, label: React.ReactNode, key?: React.Key) => (
    <Chip key={key} active={active} aria-pressed={active} onClick={onClick}>
      {label}
    </Chip>
  );
  return (
    <>
      <div className="dl-mode-row">
        <Segmented<MediaMode>
          id="media-mode"
          label={w("Tipo de download", "Download type", "Tipo de descarga")}
          value={spec.mode}
          onChange={onMode}
          options={[
            { value: "video", label: <><Film size={14} /> {t.download.modeVideo}</> },
            { value: "audio", label: <><Music size={14} /> {t.download.modeAudio}</> },
          ]}
        />
        {(probe.is_live || probe.is_upcoming) && (
          <div className="dl-live" role="group" aria-label={w("Transmissão ao vivo", "Live stream", "Transmisión en directo")}>
            <Clock size={14} aria-hidden="true" />
            {probe.is_upcoming ? (
              chip(spec.live_mode === "wait_for_premiere", () => set({ live_mode: "wait_for_premiere" }), t.download.waitPremiere)
            ) : (
              <>
                {chip(spec.live_mode === "from_start", () => set({ live_mode: "from_start" }), t.download.fromStart)}
                {chip(spec.live_mode === "from_now", () => set({ live_mode: "from_now" }), t.download.fromNow)}
              </>
            )}
          </div>
        )}
      </div>

      {spec.mode === "audio" ? (
        <div className="dl-form">
          <Field label={w("Formato", "Format", "Formato")}>
            {(
              [
                ["original", t.download.formatOriginal],
                ["mp3", "MP3"],
                ["m4a", "M4A (AAC)"],
                ["opus", "Opus"],
                ["flac", "FLAC"],
                ["alac", "ALAC"],
                ["wav", "WAV"],
                ["aiff", "AIFF"],
              ] as [AudioFormat, string][]
            ).map(([fmt, label]) => chip(spec.audio_format === fmt, () => set({ audio_format: fmt }), label, fmt))}
          </Field>
          {spec.audio_format === "mp3" && (
            <Field label={t.download.quality}>
              {chip(spec.mp3_quality === "v0", () => set({ mp3_quality: "v0" }), t.download.mp3Recommended)}
              {chip(spec.mp3_quality === "cbr320", () => set({ mp3_quality: "cbr320" }), "320\u00a0kbps CBR")}
            </Field>
          )}
          {(spec.audio_format === "wav" || spec.audio_format === "aiff") && (
            <>
              <Field label={t.download.bitDepth}>
                {(
                  [
                    ["s16", "16-bit"],
                    ["s24", "24-bit"],
                    // 32-bit float exists only in WAV.
                    ...(spec.audio_format === "wav" ? ([["f32", "32-bit float"]] as const) : []),
                  ] as [WavBitDepth, string][]
                ).map(([bd, label]) => chip(spec.wav_bit_depth === bd, () => set({ wav_bit_depth: bd }), label, bd))}
              </Field>
              <Field label={w("Taxa de amostragem", "Sample rate", "Frecuencia de muestreo")}>
                {[44100, 48000, 96000].map((hz) => chip(spec.sample_rate_hz === hz, () => set({ sample_rate_hz: hz }), kHz(hz), hz))}
              </Field>
            </>
          )}
          {note && <p className="dl-note">{note}</p>}
        </div>
      ) : (
        <div className="dl-form">
          <Field label={t.download.profile}>
            {(
              [
                ["compatible", t.download.profileCompatible],
                ["max_quality", t.download.profileMax],
                ["custom", t.download.profileCustom],
              ] as [VideoProfile, string][]
            ).map(([prof, label]) => chip(spec.video_profile === prof, () => set({ video_profile: prof }), label, prof))}
          </Field>
          {spec.video_profile === "custom" && (
            <Field label={t.download.container}>
              {(["mp4", "mkv", "webm", "mov"] as const).map((ct) => chip(spec.custom_container === ct, () => set({ custom_container: ct }), ct.toUpperCase(), ct))}
            </Field>
          )}
          {probe.video_resolutions.length > 0 && (
            <Field label={t.download.resolution}>
              {chip(spec.max_height === null, () => set({ max_height: null }), t.download.bestAvailable)}
              {/* A preset's cap that this source does not list stays visible and selected. */}
              {spec.max_height && !probe.video_resolutions.some((r) => r.height === spec.max_height) &&
                chip(true, () => set({ max_height: null }), "≤\u00a0" + spec.max_height + "p")}
              {uniqueResolutions(probe.video_resolutions).map((res) =>
                chip(
                  spec.max_height === res.height,
                  () => set({ max_height: res.height }),
                  <>
                    {res.label}
                    {res.has_hdr && <span className="dl-hdr">HDR</span>}
                  </>,
                  res.height,
                ),
              )}
            </Field>
          )}
          {probe.audio_languages.length > 1 && (
            <Field label={w("Faixa de áudio", "Audio track", "Pista de audio")}>
              {chip(!spec.audio_language || spec.audio_language === "original", () => set({ audio_language: null }), t.download.formatOriginal)}
              {probe.audio_languages.map((code) => chip(spec.audio_language === code, () => set({ audio_language: code }), languageName(code, locale), code))}
            </Field>
          )}
          {warning && (
            <div className="dl-codec" role="note">
              <span>
                {warning.lowerH264
                  ? t.download.codecWarnLower(warning.requestedH, warning.codecs, warning.lowerH264)
                  : t.download.codecWarn(warning.requestedH, warning.codecs)}
              </span>
              <div className="dl-chips">
                {warning.lowerH264 && (
                  <Button size="sm" variant="secondary" onClick={() => set({ max_height: warning.lowerH264 })}>
                    {t.download.useH264(warning.lowerH264)}
                  </Button>
                )}
                <Button size="sm" variant="secondary" onClick={() => set({ video_profile: "max_quality" })}>
                  {t.download.keepMkv(warning.requestedH)}
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() =>
                    setSpec((prev) => ({
                      ...prev,
                      video_profile: "max_quality",
                      workshop: { ...prev.workshop, video_reencode: { codec: "h264", quality: "high", prefer_gpu: true } },
                    }))
                  }
                >
                  {t.download.reencodeH264}
                </Button>
              </div>
            </div>
          )}
        </div>
      )}
    </>
  );
});
