import { describe, expect, it } from "vitest";
import { programFor } from "./OpArtCanvas";

/** A WebGL2 context that records calls, so the test sees what blocks and what does not. */
function fakeGl(parallel: boolean) {
  const calls: string[] = [];
  let linkDone = false;
  const gl = {
    VERTEX_SHADER: 1,
    FRAGMENT_SHADER: 2,
    LINK_STATUS: 3,
    COMPILE_STATUS: 4,
    createShader: () => ({}),
    createProgram: () => ({}),
    shaderSource: () => calls.push("source"),
    compileShader: () => calls.push("compile"),
    attachShader: () => calls.push("attach"),
    linkProgram: () => calls.push("link"),
    flush: () => calls.push("flush"),
    getExtension: (name: string) => (parallel && name === "KHR_parallel_shader_compile" ? { COMPLETION_STATUS_KHR: 9 } : null),
    getProgramParameter: (_p: unknown, what: number) => {
      calls.push("status:" + what);
      return what === 9 ? linkDone : true;
    },
    getShaderParameter: () => {
      calls.push("shader-status");
      return true;
    },
    getShaderInfoLog: () => "",
    getProgramInfoLog: () => "",
  };
  return { gl: gl as unknown as WebGL2RenderingContext, calls, finish: () => (linkDone = true) };
}

describe("shader program (P17)", () => {
  it("links and flushes without asking any status during the setup", () => {
    const { gl, calls } = fakeGl(true);
    expect(programFor(gl)).not.toBeNull();
    expect(calls.at(-1)).toBe("flush");
    expect(calls.indexOf("flush")).toBe(calls.indexOf("link") + 1);
    expect(calls.some((c) => c.startsWith("status") || c === "shader-status")).toBe(false);
  });

  it("polls the parallel-compile status, then reads the link status once", () => {
    const { gl, calls, finish } = fakeGl(true);
    const built = programFor(gl)!;
    expect(built.ready()).toBe(false);
    finish();
    expect(built.ready()).toBe(true);
    expect(built.ok()).toBe(true);
    expect(built.ok()).toBe(true);
    expect(calls.filter((c) => c === "status:3")).toHaveLength(1);
  });

  it("builds one program per context: a change of frozen never compiles again", () => {
    const { gl, calls } = fakeGl(false);
    const a = programFor(gl);
    const b = programFor(gl);
    expect(b).toBe(a);
    expect(calls.filter((c) => c === "link")).toHaveLength(1);
    expect(a!.ready()).toBe(true);
  });
});
