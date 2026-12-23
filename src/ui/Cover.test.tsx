import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Cover } from "./Cover";

const html = (src: string | null) => renderToStaticMarkup(<Cover src={src}><i>sem capa</i></Cover>);

describe("Cover", () => {
  it.each(["http://boladaomedia.localhost/thumb/a.img", "boladaomedia://localhost/thumb/a.img", "data:image/png;base64,AA"])("shows %s", (src) => {
    expect(html(src)).toContain(`src="${src}"`);
  });

  it.each([null, "https://i.ytimg.com/vi/x/hq.jpg", "http://boladaomedia.localhost.site.com/a.img"])("never asks for %s", (src) => {
    expect(html(src)).toBe("<i>sem capa</i>");
  });
});
