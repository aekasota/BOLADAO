import { useEffect, useRef, useState } from "react";
import { VERTEX_SHADER_GLSL, FRAGMENT_SHADER_GLSL } from "../shader/opart.glsl";

// One frame of the desktop shader. No animation loop or idle GPU work.
export function Backdrop({ theme }: { theme: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  // A phone takes the GPU back from a page left in the background, and the waves would stay
  // blank until a reload: a new canvas draws them once the page is on the screen.
  const [life, renew] = useState(0);
  useEffect(() => {
    const canvas = ref.current!;
    let timer: number | undefined;
    const back = () => {
      if (!document.hidden) renew((n) => n + 1);
    };
    const lost = () => {
      canvas.style.visibility = "hidden";
      if (!document.hidden) timer = window.setTimeout(back, 500);
      else document.addEventListener("visibilitychange", back);
    };
    canvas.addEventListener("webglcontextlost", lost);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", back);
      canvas.removeEventListener("webglcontextlost", lost);
    };
  }, [life]);
  useEffect(() => {
    const canvas = ref.current!;
    const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, preserveDrawingBuffer: true });
    if (!gl) return;
    const program = gl.createProgram();
    if (!program) return;
    for (const [type, source] of [
      [gl.VERTEX_SHADER, VERTEX_SHADER_GLSL],
      [gl.FRAGMENT_SHADER, FRAGMENT_SHADER_GLSL],
    ] as const) {
      const shader = gl.createShader(type);
      if (!shader) return;
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
      gl.deleteShader(shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
    const at = (key: string) => gl.getUniformLocation(program, key);
    const draw = () => {
      const ratio = Math.min(
        window.devicePixelRatio,
        1.4,
        1050 / Math.max(canvas.clientWidth, canvas.clientHeight),
      );
      canvas.width = canvas.clientWidth * ratio;
      canvas.height = canvas.clientHeight * ratio;
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.useProgram(program);
      gl.uniform2f(at("uRes"), canvas.width, canvas.height);
      gl.uniform1f(at("uMobileZoom"), Math.min(1.4, Math.max(0, canvas.height / canvas.width - 0.8)));
      gl.uniform1f(at("uTime"), 4.5);
      gl.uniform1f(at("uPhase"), 0.33);
      gl.uniform1f(at("uDuty"), 0.59);
      gl.uniform1f(at("uOutside"), 1);
      gl.uniform1f(at("uDensity"), 1.22);
      for (const c of ["a", "b"]) {
        const hex = getComputedStyle(canvas)
          .getPropertyValue("--op-" + c)
          .trim();
        const rgb = Number.parseInt(hex.slice(1), 16);
        gl.uniform3f(
          at("uCol" + c.toUpperCase()),
          (rgb >> 16) / 255,
          ((rgb >> 8) & 255) / 255,
          (rgb & 255) / 255,
        );
      }
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      canvas.style.visibility = "visible";
    };
    draw();
    const observer = new ResizeObserver(draw);
    observer.observe(canvas);
    return () => {
      observer.disconnect();
      gl.deleteProgram(program);
    };
  }, [theme, life]);
  return <canvas key={life} aria-hidden ref={ref} />;
}
