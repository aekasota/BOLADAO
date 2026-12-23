import {describe,it,expect,vi} from "vitest";
import {attempt, useQueueStore, type ProgressEvent} from "./queueStore";
import {rootFor} from "./settingsStore";
import {fallbackSettings, type Job} from "../lib/ipc";

describe("comandos da fila que falham",()=>{
  it("mostram a mensagem do backend e repetem só a ação que falhou",async()=>{
    let calls=0;
    const pause=()=>{calls++;return calls===1?Promise.reject("A tarefa já terminou."):Promise.resolve()};
    await attempt(pause,"fallback");
    const issue=useQueueStore.getState().issue;
    expect(issue?.text).toBe("A tarefa já terminou.");
    await issue?.retry();
    expect(calls).toBe(2);
    expect(useQueueStore.getState().issue).toBeNull();
    await attempt(()=>Promise.reject(new Error("x")),"Não foi possível pausar.");
    expect(useQueueStore.getState().issue?.text).toBe("Não foi possível pausar.");
    useQueueStore.setState({issue:null});
  });
});
describe("pasta atual de um preset",()=>{
  it("usa as pastas atuais dos Ajustes, não a gravada no preset",()=>{
    const settings={...fallbackSettings(),music_root:"M:\\Música",video_root:"V:\\Vídeos",
      platform_rules:[{platform:"youtube",enabled:true,custom_root:"Y:\\YT",template:""},
        {platform:"vimeo",enabled:false,custom_root:"X:\\Off",template:""}]};
    expect(rootFor(settings,"audio")).toBe("M:\\Música");
    expect(rootFor(settings,"video","vimeo")).toBe("V:\\Vídeos");
    expect(rootFor(settings,"audio","youtube")).toBe("Y:\\YT");
  });
});

describe("queue progress",()=>{
  it.each([1000,10000])("batches bursts for %i jobs and honors terminal updates",n=>{
    vi.useFakeTimers();
    const {setJobs,applyProgressEvent}=useQueueStore.getState();
    const jobs=Array.from({length:n},(_,i)=>({id:String(i),state:"downloading",sequence:0,attempts:1} as Job));
    setJobs(jobs);
    const event=(sequence:number)=>({id:String(n-1),state:"downloading",attempts:1,sequence,
      equivalent_cmd:sequence===1?"known":"",progress:{pct:sequence/100}} as ProgressEvent);
    const changed=vi.fn();
    const off=useQueueStore.subscribe(changed);
    try{
      for(let i=1;i<=50;i++)applyProgressEvent(event(i));
      applyProgressEvent(event(8));
      vi.advanceTimersByTime(35);
      const list=useQueueStore.getState().jobs;
      expect(changed).toHaveBeenCalledTimes(1);
      expect(list[n-1]).toMatchObject({sequence:50,equivalent_cmd:"known"});
      expect(list[0]).toBe(jobs[0]);
      applyProgressEvent(event(51));
      setJobs([{...jobs[n-1],state:"done"}]);
      vi.runAllTimers();
      expect(useQueueStore.getState().jobs[0].state).toBe("done");
    }finally{off();vi.useRealTimers();setJobs([])}
  });
});
