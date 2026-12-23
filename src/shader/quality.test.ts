import {it,expect} from "vitest";
import {AdaptiveQualityController} from "./quality";
it("recovers resolution after sustained headroom",()=>{
  const quality=new AdaptiveQualityController();
  for(let i=0;i<60;i++)quality.recordFrameTimeMs(15);
  expect(quality.getRenderScale(1)).toBe(0.85);
  for(let i=0;i<299;i++)quality.recordFrameTimeMs(5);
  expect(quality.getRenderScale(1)).toBe(0.85);
  expect(quality.recordFrameTimeMs(5)).toBe(true);
  expect(quality.getRenderScale(1)).toBe(1);
});
