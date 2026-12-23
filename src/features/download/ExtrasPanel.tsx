import React from "react";
import { Sparkles } from "../../ui/icons";
import type { Delivery, DownloadSpec, ProbeResult, SponsorBlockAction, SubtitleMode } from "../../lib/ipc";
import { useT } from "../../i18n";
import { Button, Chip, Slider, TimeField, Toggle } from "../../ui/Primitives";
import { LinkCuts } from "../studio/LinkCuts";
import type { emptyEdit } from "../studio/metadataModel";
import { RemoteSample } from "../studio/RemoteSample";
import { useWords } from "../../i18n/words";
import { Field } from "./FormatChoices";
import { clipEdge } from "./model";

const SPONSORBLOCK_CATS = ["sponsor", "selfpromo", "interaction", "intro", "outro", "preview", "filler", "music_offtopic"] as const;

type SetSpec = React.Dispatch<React.SetStateAction<DownloadSpec>>;

/** Level 2: subtitles, chapters, the clip, SponsorBlock and joining a playlist. */
export const ExtrasPanel = React.memo(function ExtrasPanel({ id, spec, setSpec, probe, later, source, edits, delivery, invalidSize }: {
  id: string;
  spec: DownloadSpec;
  setSpec: SetSpec;
  probe: ProbeResult;
  later: string;
  source: string;
  edits: typeof emptyEdit;
  delivery: Delivery | undefined;
  invalidSize: boolean;
}) {
  const t = useT();
  const w = useWords();
  const set = (patch: Partial<DownloadSpec>) => setSpec((prev) => ({ ...prev, ...patch }));
  const chip = (active: boolean, onClick: () => void, label: React.ReactNode, key?: React.Key) => (
    <Chip key={key} active={active} aria-pressed={active} onClick={onClick}>
      {label}
    </Chip>
  );
  const duration = probe.duration_s ?? 0;
  const cut = spec.section_start_s !== null || spec.section_end_s !== null;
  const musicClip = spec.sponsorblock_action === "remove" && spec.sponsorblock_categories.length === 1 && spec.sponsorblock_categories[0] === "music_offtopic";
  return (
    <div id={id} className="dl-subpanel">
      <div className="dl-form">
        {spec.mode === "audio" ? (
          <Field label={w("Metadados", "Metadata", "Metadatos")}>
            <Toggle
              checked={spec.embed_square_cover}
              disabled={spec.audio_format === "wav" || spec.audio_format === "aiff"}
              onChange={(v) => set({ embed_square_cover: v })}
              label={t.download.squareCover}
            />
            <Toggle checked={spec.parse_artist_title} onChange={(v) => set({ parse_artist_title: v })} label={t.download.splitArtistTitle} />
            <Toggle checked={spec.clean_music_title} onChange={(v) => set({ clean_music_title: v })} label={t.download.cleanTitle} />
          </Field>
        ) : (
          <>
            <Field label={t.download.subtitles}>
              {(
                [
                  ["off", t.download.subsOff],
                  ["embed", t.download.subsEmbed],
                  ["sidecar_srt", t.download.subsSidecar],
                ] as [SubtitleMode, string][]
              ).map(([m, l]) => chip(spec.subtitle_mode === m, () => set({ subtitle_mode: m }), l, m))}
              {spec.subtitle_mode !== "off" && (
                <Toggle checked={spec.include_auto_subs} onChange={(v) => set({ include_auto_subs: v })} label={t.download.includeAutoSubs} />
              )}
            </Field>
            <Field label={w("Capítulos", "Chapters", "Capítulos")}>
              <Toggle checked={spec.embed_chapters} onChange={(v) => set({ embed_chapters: v })} label={t.download.embedChapters} />
              {probe.chapters.length > 0 && (
                <Toggle checked={spec.split_chapters} onChange={(v) => set({ split_chapters: v })} label={t.download.splitChapters(probe.chapters.length)} />
              )}
            </Field>
          </>
        )}

        {duration > 2 && (
          <>
            {/* One clip here, in clock time; several clips go through "Editar trechos" below. */}
            <Field label={w("Trecho", "Clip", "Corte")}>
              <span className="dl-clip-times">
                <TimeField
                  size="sm"
                  label={w("Início do trecho", "Clip start", "Inicio del corte")}
                  value={spec.section_start_s ?? 0}
                  min={0}
                  max={duration}
                  onChange={(n) => {
                    const patch = clipEdge(spec.section_start_s, spec.section_end_s, duration, "start", n);
                    if (patch) set(patch);
                  }}
                />
                <span aria-hidden="true">–</span>
                <TimeField
                  size="sm"
                  label={w("Fim do trecho", "Clip end", "Fin del corte")}
                  value={spec.section_end_s ?? duration}
                  min={0}
                  max={duration}
                  onChange={(n) => {
                    const patch = clipEdge(spec.section_start_s, spec.section_end_s, duration, "end", n);
                    if (patch) set(patch);
                  }}
                />
              </span>
              {cut && (
                <>
                  <Toggle checked={spec.force_keyframes_at_cuts} onChange={(v) => set({ force_keyframes_at_cuts: v })} label={t.download.preciseCut} />
                  <Button size="sm" variant="ghost" onClick={() => set({ section_start_s: null, section_end_s: null })}>
                    {t.download.wholeMedia}
                  </Button>
                </>
              )}
            </Field>
            <div className="dl-span">
              <Slider
                min={0}
                max={Math.round(duration)}
                step={1}
                value={[Math.round(spec.section_start_s ?? 0), Math.round(spec.section_end_s ?? duration)]}
                onValueChange={([a, b]) => set({ section_start_s: a > 0 ? a : null, section_end_s: b < Math.round(duration) ? b : null })}
                ariaLabel={t.download.cutRangeAria}
              />
              <LinkCuts later={later} key={probe.url} source={source} info={probe} spec={spec} edits={edits} delivery={delivery} update={setSpec} invalidSize={invalidSize} />
              <RemoteSample key={"s" + probe.url} info={probe} spec={spec} update={setSpec} />
            </div>
          </>
        )}

        <Field label="SponsorBlock">
          {(
            [
              ["off", t.download.sponsorOff],
              ["remove", t.download.sponsorRemove],
              ["mark", t.download.sponsorMark],
            ] as [SponsorBlockAction, string][]
          ).map(([act, label]) => chip(spec.sponsorblock_action === act, () => set({ sponsorblock_action: act }), label, act))}
          {chip(musicClip, () => set({ sponsorblock_action: "remove", sponsorblock_categories: ["music_offtopic"] }), <><Sparkles size={12} /> {t.download.sponsorMusicClip}</>)}
        </Field>
        {spec.sponsorblock_action !== "off" && (
          <Field label={w("Categorias", "Categories", "Categorías")}>
            {SPONSORBLOCK_CATS.map((cat) => {
              const on = spec.sponsorblock_categories.includes(cat);
              return chip(
                on,
                () =>
                  setSpec((prev) => ({
                    ...prev,
                    sponsorblock_categories: on ? prev.sponsorblock_categories.filter((c) => c !== cat) : [...prev.sponsorblock_categories, cat],
                  })),
                t.download.sponsorCats[cat],
                cat,
              );
            })}
          </Field>
        )}

        {probe.is_playlist && (
          <Field label="Playlist">
            <Toggle
              checked={spec.concat_playlist}
              onChange={(v) => set({ concat_playlist: v })}
              label={w("Juntar a playlist em um único arquivo", "Join the playlist into one file", "Unir la playlist en un solo archivo")}
            />
          </Field>
        )}
      </div>
    </div>
  );
});
