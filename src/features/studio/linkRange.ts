export function linkStart(raw: string, duration: number) {
  try {
    const url = new URL(raw);
    const text = url.searchParams.get("t") ?? url.searchParams.get("start")
      ?? new URLSearchParams(url.hash.slice(1)).get("t") ?? "";
    const m = /^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+(?:\.\d+)?)s?)?$/i.exec(text);
    if (!m) return null;
    const n = (+m[1] || 0) * 3600 + (+m[2] || 0) * 60 + (+m[3] || 0);
    return n > 0 && n < duration ? n : null;
  } catch { return null; }
}

export function rangeUs(start: number, end: number, duration: number) {
  const from = Math.round(start * 1e6), to = Math.round(end * 1e6);
  if (![from,to].every(Number.isSafeInteger) || from < 0 || to <= from || to > Math.round(duration * 1e6)) return null;
  return { from, to };
}

export interface Mark {id:string;name:string;from:number;to:number}

// Coordinates are integer microseconds on the original source, never on the proxy.
export function moveMark(mark:Mark,part:Partial<Mark>,duration:number):Mark{
  const next={...mark,...part};
  if(!Number.isSafeInteger(next.from)||!Number.isSafeInteger(next.to)||next.from<0||
     next.to>Math.round(duration*1e6)||next.to-next.from<10000)return mark;
  return next;
}

export function combineMarks(marks:Mark[]){
  const result:Mark[]=[];
  for(const mark of marks){
    let merged={...mark},slot=result.length;
    for(let i=0;i<result.length;){
      const other=result[i];
      if(other.to<=merged.from||other.from>=merged.to){i++;continue}
      if(i<slot){slot=i;merged={...other,from:merged.from,to:merged.to}}
      merged.from=Math.min(merged.from,other.from);
      merged.to=Math.max(merged.to,other.to);
      result.splice(i,1);
    }
    result.splice(slot,0,merged);
  }
  return result;
}

export function draftRows(marks:Mark[]){
  return marks.map(m=>[m.from,m.to,/https?:\/\/|[?&](token|sig|key|expires)=/i.test(m.name)?"":m.name.slice(0,112)]);
}
export function decodeDraft(value:unknown,duration:number){
  if(!Array.isArray(value)||!value.length||value.length>32)return;
  const items:Mark[]=[];
  for(const row of value){
    if(!Array.isArray(row)||row.length!==3||typeof row[2]!=="string"||row[2].length>112)return;
    const [from,to,name]=row;
    if(!Number.isSafeInteger(from)||!Number.isSafeInteger(to)||from<0||to-from<10000||to>Math.round(duration*1e6))return;
    items.push({from,to,name:name||String(items.length+1),id:crypto.randomUUID()});
  }
  return items;
}
export function sampleBounds(cursor:number,duration:number){
  const start=Math.max(0,Math.min(cursor-3,duration-30));
  return {start,end:Math.min(duration,start+30)};
}
