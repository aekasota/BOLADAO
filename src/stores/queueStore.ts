import { create } from "zustand";
import { api, Job } from "../lib/ipc";

export type ProgressEvent = Pick<Job, "id" | "state" | "progress" | "equivalent_cmd"> & { attempts:number; sequence:number };
interface QueueState {
  jobs: Job[];
  initialized: boolean;
  storageError: boolean;
  /** The last queue command that failed, with its retry (shown at the top of the Queue). */
  issue: QueueIssue | null;
  selectedIds: string[];
  expandedId: string | null;
  loadQueue: () => Promise<void>;
  setJobs: (jobs: Job[]) => void;
  applyProgressEvent: (ev: ProgressEvent) => void;
  toggleSelect: (id: string, multi: boolean) => void;
  clearSelection: () => void;
  setExpandedId: (id: string | null) => void;
}

export type QueueIssue = { text: string; retry: () => Promise<unknown> };

/**
 * Runs a queue command. The commands reject with a message in the app language; a
 * failure stays visible with "Try again", which repeats just that command.
 */
export async function attempt(run: () => Promise<unknown>, fallback: string): Promise<boolean> {
  try {
    await run();
    if (useQueueStore.getState().issue) useQueueStore.setState({ issue: null });
    return true;
  } catch (e) {
    const text = typeof e === "string" && e.trim() ? e : fallback;
    useQueueStore.setState({ issue: { text, retry: () => attempt(run, fallback) } });
    return false;
  }
}

let index = new Map<string,number>();
const buffered = new Map<string,ProgressEvent>();
let timer: ReturnType<typeof setTimeout> | undefined;
function replace(jobs:Job[]){
  clearTimeout(timer);
  timer=undefined;
  index=new Map(jobs.map((job,i)=>[job.id,i]));
  const next=mergeProgress(jobs,buffered.values(),index);
  buffered.clear();
  return {jobs:next,initialized:true};
}

export function mergeProgress(jobs:Job[],events:Iterable<ProgressEvent>,positions:Map<string,number>){
  let next=jobs;
  for(const ev of events){
    const i=positions.get(ev.id);
    if(i==null)continue;
    const job=next[i];
    if(!job||job.id!==ev.id||job.attempts!==ev.attempts||ev.sequence<=(job.sequence??0)
      ||["paused","failed","done","canceled","queued"].includes(job.state))continue;
    if(next===jobs)next=jobs.slice();
    next[i]={...job,state:ev.state,progress:ev.progress,sequence:ev.sequence,
      equivalent_cmd:ev.equivalent_cmd||job.equivalent_cmd};
  }
  return next;
}

export const useQueueStore = create<QueueState>((set, get) => ({
  storageError: false,
  issue: null,
  jobs: [],
  initialized: false,
  selectedIds: [],
  expandedId: null,

  loadQueue: async () => {
    const initial = get().jobs;
    const jobs = await api.getQueue();
    if (get().jobs === initial) set(replace(jobs));
  },

  setJobs: (jobs) => set(replace(jobs)),
  applyProgressEvent: (ev) => {
    const prev=buffered.get(ev.id);
    if(prev?.attempts===ev.attempts && prev.sequence>=ev.sequence)return;
    buffered.set(ev.id,!ev.equivalent_cmd && prev?.attempts===ev.attempts && prev.equivalent_cmd?
      {...ev,equivalent_cmd:prev.equivalent_cmd}:ev);
    if(timer!==undefined)return;
    timer=setTimeout(()=>{
      timer=undefined;
      const jobs=get().jobs;
      const next=mergeProgress(jobs,buffered.values(),index);
      buffered.clear();
      if(jobs!==next)set({jobs:next});
    },32);
  },

  toggleSelect: (id, multi) =>
    set((st) => {
      if (!multi) {
        return {
          selectedIds: st.selectedIds.length === 1 && st.selectedIds[0] === id ? [] : [id],
        };
      }
      return {
        selectedIds: st.selectedIds.includes(id)
          ? st.selectedIds.filter((x) => x !== id)
          : [...st.selectedIds, id],
      };
    }),

  clearSelection: () => set({ selectedIds: [] }),

  setExpandedId: (id) => set((st) => ({ expandedId: st.expandedId === id ? null : id })),
}));
