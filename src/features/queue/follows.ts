import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { DownloadSpec, PlaylistEntryPreview as Item, ProbeResult } from "../../lib/ipc";
export interface Follow {
  _resolved?:{key:string;job:string;state:string};
  premieres?:boolean;
  baseline?:boolean;
  unknown?:number;
  cursor?: {start:number;anchor:string}|null;
  positions?:number;
  checkedAt?:number;
  retryAt?:number|null;
  reason?:string|null;
  id: string;
  url: string;
  title: string;
  spec: DownloadSpec;
  seen: string[];
  pending: Item[];
  pendingCount?: number;
  reviewVersion?: string;
  seenCount?: number;
  interval: number;
  since?: string;
  presetId?: string;
  days?: number[];
  at?: number;
  failures?: number;
  last: number;
  next: number;
  paused: boolean;
  automatic: boolean;
  include: string;
  exclude: string;
  shorts: boolean;
  live: boolean;
  min: number;
  max: number;
  failed: boolean;
}
export const identity = (e: Item) => e.id || e.url.split("#")[0];
const normal = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
export function nextCheck(f: Pick<Follow,"interval"|"days"|"at">,now:number) {
  if (f.days?.length) {
    const minute=f.at??540;
    for(let i=0;i<=7;i++){
      const date=new Date(now);
      date.setDate(date.getDate()+i);
      date.setHours(Math.floor(minute/60),minute%60,0,0);
      if(date.getTime()>now && f.days.includes(date.getDay()))return date.getTime();
    }
  }
  return now + Math.max(15,f.interval)*60000;
}
export function scan(f: Follow, items: Item[], now: number) {
  if (!items.length) throw new Error("empty");
  const seen = new Set(f.seen),
    pending = f.pending.slice();
  for (const item of items) {
    const id = identity(item);
    if (!id || seen.has(id) || !/^https?:\/\//i.test(item.url)) continue;
    if(f.since && (!item.published||item.published<f.since))continue;
    const title = normal(item.title);
    if (
      (!f.shorts && item.is_short) ||
      (item.is_premiere ? !(f.premieres??f.live) : !f.live&&item.is_live) ||
      (f.include && !title.includes(normal(f.include))) ||
      (f.exclude && title.includes(normal(f.exclude)))
    )
      continue;
    if (
      (f.min && (!item.duration_s || item.duration_s < f.min)) ||
      (f.max && (!item.duration_s || item.duration_s > f.max))
    )
      continue;
    seen.add(id);
    pending.push({ ...item, thumb_url: null });
  }
  return { ...f, seen: Array.from(seen), pending, failed: false, last: now, failures: 0, next: nextCheck(f,now) };
}
export function backfill(f: Follow, items: Item[], owned: boolean[], from?: string) {
  if (items.length !== owned.length) throw Error("incomplete");
  const eligible = items.filter(
    (item, i) => !owned[i] && (!from || (!!item.published && item.published >= from)),
  );
  if (!eligible.length) return [];
  const baseline = { ...f, seen: f.pending.map(identity), pending: [] };
  return scan(baseline, eligible, Date.now()).pending;
}
export function followOf(p: ProbeResult, spec: DownloadSpec, now: number): Follow {
  return {
    id: p.classification.platform_id + ":" + (p.id || p.url),
    url: p.url,
    title: p.playlist_title || p.title,
    spec: { ...spec, extra_ytdlp_args: [] },
    seen: p.entries.map(identity),
    pending: [],
    interval: 60,
    last: now,
    next: now + 3600000,
    automatic: false,
    paused: false,
    include: "",
    exclude: "",
    shorts: true,
    live: false,
    min: 0,
    max: 0,
    failed: false,
  };
}
/** The last action that failed, with the way to repeat it. */
export type FollowFailure = { kind: "load" | "save" | "check" | "review"; retry: () => Promise<unknown> };
type Model = { items: Follow[]; busy: string; error: FollowFailure | false; loaded: boolean };
export const useFollows = create<Model>(() => ({ items: [], busy: "", error: false, loaded: false }));
const fail = (kind: FollowFailure["kind"], retry: FollowFailure["retry"]) =>
  useFollows.setState({ error: { kind, retry } });
let writes = Promise.resolve();
export async function loadFollows(force=false) {
  if (!force&&useFollows.getState().loaded) return;
  const pending=writes;
  await pending.catch(()=>{});
  try {
    const items = await invoke<Follow[]>("follow_summaries");
    if(pending===writes)useFollows.setState({ items, loaded: true });
  } catch {
    fail("load", () => loadFollows(true));
  }
}
export function saveFollow(id: string, patch: Partial<Follow> | null) {
  const model = useFollows.getState();
  if (!model.loaded) return Promise.reject(Error("storage"));
  const items=model.items.slice(),i=items.findIndex(f=>f.id===id);
  if(patch){
    const next={...items[i],...patch} as Follow;
    delete next._resolved;
    if(["url","min","max","include","exclude","shorts","live","premieres","since"].some(key=>key in patch))next.cursor=null;
    if(i<0)items.push(next);else items[i]=next;
  }else if(i>=0)items.splice(i,1);
  useFollows.setState({ items });
  writes = writes
    .catch(() => {})
    .then(async () => {
      try {
        await invoke("patch_follow", {id,patch});
        useFollows.setState({ error: false });
      } catch (e) {
        // The list goes back to what the backend has; the retry sends the same change again.
        fail("save", () => saveFollow(id, patch));
        void loadFollows(true);
        throw e;
      }
    });
  return writes;
}
export async function reviewFollow(id:string, items:Item[], action:"add"|"skip"|"queue"|"all", reviewVersion?:string) {
  await writes.catch(()=>{});
  try {
    await invoke("review_follow",{id,all:action==="all",reviewVersion,keys:items.map(identity),skip:action==="skip",add:action==="add"?items:[]});
    useFollows.setState({error:false});
  } catch (error) {
    if (error==="review_changed") {
      useFollows.setState({error:false});
      return "review_changed" as const;
    }
    fail("review", () => reviewFollow(id, items, action, reviewVersion));
  } finally {
    await loadFollows(true);
  }
}
export async function checkFollow(id: string, selected?: Item[]|"all", reviewVersion?: string) {
  const state = useFollows.getState();
  if (state.busy) return;
  const f = state.items.find((e) => e.id === id);
  if (!f || f.paused) return;
  useFollows.setState({ busy: id });
  try {
    if (selected) {
      return await reviewFollow(id,selected==="all"?[]:selected,selected==="all"?"all":"queue",reviewVersion);
    }
    // A write that failed earlier is already reported; it must not block this check.
    await writes.catch(() => {});
    await invoke("check_follow",{id});
    useFollows.setState({ error: false });
    await loadFollows(true);
  } catch {
    fail("check", () => checkFollow(id));
    await loadFollows(true);
  } finally {
    useFollows.setState({ busy: "" });
  }
}
