import { it, expect } from "vitest";
import { linkStart, rangeUs } from "./linkRange";
it("offers a URL marker only inside the source timeline", () => {
  expect(linkStart("https://youtu.be/example?t=1h2m3s",4000)).toBe(3723);
  expect(linkStart("https://example.org/#t=3.12s",7)).toBe(3.12);
  expect(linkStart("https://example.org/?start=7",7)).toBeNull();
  expect(linkStart("https://example.org/?t=-4",7)).toBeNull();
});
it("rejects empty cuts and preserves microseconds before export", () => {
  expect(rangeUs(0,0,1)).toBeNull();
  expect(rangeUs(2,1,3)).toBeNull();
  expect(rangeUs(1,4,3)).toBeNull();
  expect(rangeUs(.1+.2,1.234567,3)).toEqual({from:300000,to:1234567});
});

import {combineMarks,moveMark,decodeDraft,draftRows,sampleBounds} from "./linkRange";
const mark=(i:number,start:number,end:number)=>({id:String(i),name:"M"+i,from:start*1e6,to:end*1e6});
it("mescla apenas interseções e conserva a ordem, inclusive quando um corte une dois outros",()=>{
  const a=mark(1,6,7),b=mark(2,0,1),c=mark(3,2,3);
  expect(combineMarks([a,b,c,mark(4,.5,2.5),mark(5,3,4)])).toEqual([a,mark(2,0,3),mark(5,3,4)]);
  expect(combineMarks([a,b,c,mark(4,.5,6.5)])).toEqual([mark(1,0,7)]);
});
it("limita a amostra e mantém as coordenadas na revisão original",()=>{
  expect(sampleBounds(3,8)).toEqual({start:0,end:8});
  expect(sampleBounds(1200,7200)).toEqual({start:1197,end:1227});
  expect(sampleBounds(7199,7200)).toEqual({start:7170,end:7200});
  const a=mark(1,1,2);
  expect(moveMark(a,{to:2000001},2)).toBe(a);
  expect(moveMark(a,{from:1123456},2).from).toBe(1123456);
});
it("um rascunho de link guarda até 32 trechos, o teto do editor de link",()=>{
  const rows=Array.from({length:32},(_,i)=>[i*1e6,i*1e6+10000,"T"+i]);
  expect(decodeDraft(rows,40)).toHaveLength(32);
  expect(decodeDraft([...rows,[0,10000,"extra"]],40)).toBeUndefined();
  // The editor keeps each clip's own name, cut to 112 characters.
  expect(draftRows([{...mark(1,0,1),name:"x".repeat(200)}])[0][2]).toHaveLength(112);
});
it("recusa tempos inválidos, revisões mais curtas e dados sensíveis no rascunho",()=>{
  const rows=draftRows([{...mark(1,2,3),name:"https://example.org/?token=secret"}]);
  expect(rows).toEqual([[2000000,3000000,""]]);
  expect(decodeDraft(rows,2)).toBeUndefined();
  expect(decodeDraft([[1,1,"invalid"]],8)).toBeUndefined();
  expect(decodeDraft(rows,3)?.[0].to).toBe(3000000);
});
