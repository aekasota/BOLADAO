import React, { useEffect, useRef } from "react";
import { FRAGMENT_SHADER_GLSL, VERTEX_SHADER_GLSL } from "./opart.glsl";
import { ShaderPhysics } from "./physics";
import { AdaptiveQualityController } from "./quality";
import { useAppStore } from "../stores/appStore";
import { useLimiterStore } from "../stores/limiterStore";
import { useSettingsStore } from "../stores/settingsStore";
import { useReduceMotion } from "../app/motion";
import { useWindowMinimized } from "../lib/away";

type Built = { prog: WebGLProgram; ready(): boolean; ok(): boolean };
/** One program per context: a change of `frozen` reruns the setup, never the compiler. */
const programs = new WeakMap<WebGL2RenderingContext, Built>();

/**
 * Compiles and links without waiting: reading COMPILE_STATUS or LINK_STATUS right away blocks
 * the main thread until the driver is done (290–770 ms at every start). With
 * KHR_parallel_shader_compile the setup polls COMPLETION_STATUS_KHR once per frame instead.
 */
export function programFor(gl: WebGL2RenderingContext): Built | null {
  const cached = programs.get(gl);
  if (cached) return cached;
  const vs = gl.createShader(gl.VERTEX_SHADER);
  const fs = gl.createShader(gl.FRAGMENT_SHADER);
  const prog = gl.createProgram();
  if (!vs || !fs || !prog) return null;
  gl.shaderSource(vs, VERTEX_SHADER_GLSL);
  gl.compileShader(vs);
  gl.shaderSource(fs, FRAGMENT_SHADER_GLSL);
  gl.compileShader(fs);
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  // Sends the commands now, so the GPU process compiles while the page goes on.
  gl.flush();
  const ext = gl.getExtension("KHR_parallel_shader_compile");
  let linked: boolean | null = null;
  const built: Built = {
    prog,
    ready: () => !ext || gl.getProgramParameter(prog, ext.COMPLETION_STATUS_KHR) === true,
    ok: () => {
      if (linked === null) {
        linked = gl.getProgramParameter(prog, gl.LINK_STATUS) === true;
        if (!linked)
          console.error("[OpArtCanvas] Shader error:", gl.getShaderInfoLog(vs), gl.getShaderInfoLog(fs), gl.getProgramInfoLog(prog));
      }
      return linked;
    },
  };
  programs.set(gl, built);
  return built;
}

/**
 * The shader stands still with the app's "Reduce motion", the system's reduced-motion preference
 * or Game Mode. The React side (theme, uniforms and stage redraws) and the frame loop both ask
 * this, so a still shader always gets a new frame when something it shows changes.
 */
export function shaderFrozen(appReduce: boolean, systemReduce: boolean, gameMode: boolean): boolean {
  return appReduce || systemReduce || gameMode;
}

export type FrameState = {
  frozen: boolean;
  /** Minimized, asked of Tauri: WebView2 keeps document.hidden false and the rAF running. */
  minimized: boolean;
  hidden: boolean;
  /** This display frame is due under the frame budget (FramePacer). */
  due: boolean;
};

/**
 * What the loop does on a display frame: "freeze" draws one still frame and ends the loop,
 * "stop" ends it with nothing drawn (minimized; the restore wakes it), "wait" skips this frame,
 * "draw" draws.
 */
export function frameStep(s: FrameState): "freeze" | "stop" | "wait" | "draw" {
  if (s.frozen) return "freeze";
  if (s.minimized) return "stop";
  if (s.hidden || !s.due) return "wait";
  return "draw";
}

/**
 * Time between frames. "Background frame rate" in Appearance: the display (`null`, the default)
 * draws on every vsync; 60 or 30 cap it there. After 30 s out of focus 15 fps is one more cap,
 * and the lower rate wins. Minimized, Game Mode and reduced motion stop it anyway. The physics
 * integrates by dt, so the visual speed is the same at any rate.
 */
export function frameBudget(
  q: Pick<AdaptiveQualityController, "targetFrameIntervalMs">,
  fps: number | null | undefined,
): number {
  const cap = fps === 60 || fps === 30 ? 1000 / fps : 0;
  return Math.max(q.targetFrameIntervalMs(), cap);
}

/**
 * When the frame drawn now was due. Capped, the next one is due a budget after this one was
 * due, not after it was drawn: on a 144 Hz display, counting from the draw makes a 60 cap draw
 * every third vsync (48 fps). Without a cap, on the first frame or far behind (a stall), it
 * counts from now, so frames never come in a burst.
 */
export function frameDue(lastDue: number, now: number, budgetMs: number): number {
  if (!lastDue || budgetMs <= 0 || now - lastDue >= 2 * budgetMs) return now;
  return lastDue + budgetMs;
}

/** Display frame intervals behind the refresh estimate. */
const REFRESH_SAMPLES = 31;
/** New intervals between two estimates: the sort runs every 8 display frames, not on each. */
const REFRESH_EVERY = 8;

/**
 * Which display frames to draw under a frame budget (frameBudget). Without a budget, all of
 * them. Near a whole number k of refreshes, every k-th one, counted from the last drawn frame:
 * a cap never catches up, so no frame comes one refresh early. Near means up to 3% over k (30 at
 * 60 or 61 Hz goes a little over the cap) or up to a tenth of a refresh under it (30 at 57.9 Hz,
 * 60 at 116 Hz, a few percent under the cap): averaging the cap there would alternate 1 and 2
 * refreshes. Otherwise (60 at 144 Hz) the budget holds on average (frameDue): 2 and 3 in turn.
 */
export class FramePacer {
  /** When the last drawn frame was due (frameDue); 0 before the first one. */
  private due = 0;
  /** When the last frame was drawn; 0 before the first one. */
  private drawn = 0;
  /** The previous display frame, for the refresh estimate. */
  private prev = 0;
  /** Recent frame intervals, a ring; NaN where none yet (sorted last). Allocated once. */
  private intervals = new Float64Array(REFRESH_SAMPLES).fill(Number.NaN);
  private sorted = new Float64Array(REFRESH_SAMPLES);
  private next = 0;
  private count = 0;
  private fresh = 0;
  private refresh = 0;
  /** The last answer counted whole refreshes. */
  private whole = false;

  /** Starts over: the next display frame is drawn at once (start, wake after a pause). */
  reset() {
    this.due = 0;
    this.drawn = 0;
    this.prev = 0;
  }

  /** Time between refreshes of the display; 0 while unknown. */
  refreshMs(): number {
    return this.refresh;
  }

  /**
   * The mean of the recent intervals near their median: a dropped frame does not count, and the
   * jitter of the timestamps averages out (a median alone moved enough to take 4.8 refreshes for 5).
   */
  private estimate() {
    this.sorted.set(this.intervals);
    this.sorted.sort();
    const median = this.sorted[this.count >> 1];
    let sum = 0;
    let near = 0;
    for (let i = 0; i < this.count; i++) {
      const gap = this.sorted[i];
      if (Math.abs(gap - median) > median / 4) continue;
      sum += gap;
      near++;
    }
    this.refresh = sum / near;
    this.fresh = 0;
  }

  /** Asked on every display frame, `now` being its rAF timestamp. */
  isDue(now: number, budgetMs: number): boolean {
    const gap = now - this.prev;
    // A pause or a long hitch is not a refresh.
    if (this.prev && gap > 0 && gap < 100) {
      this.intervals[this.next] = gap;
      this.next = (this.next + 1) % REFRESH_SAMPLES;
      this.count = Math.min(this.count + 1, REFRESH_SAMPLES);
      this.fresh++;
      if (this.count >= 5 && (!this.refresh || this.fresh >= REFRESH_EVERY)) this.estimate();
    }
    this.prev = now;
    this.whole = false;
    if (!this.drawn || budgetMs <= 0) return true;
    const refresh = this.refresh;
    const k = refresh > 0 ? Math.round(budgetMs / refresh) : 0;
    const off = refresh > 0 ? budgetMs / refresh - k : 1;
    if (k >= 1 && (off >= 0 ? off <= 0.03 * k : off >= -0.1)) {
      this.whole = true;
      return now - this.drawn >= (k - 0.5) * refresh;
    }
    return now - this.due >= budgetMs - 2;
  }

  /** The frame at `now` was drawn. */
  drew(now: number, budgetMs: number) {
    // Counting whole refreshes, the average starts again from this frame: it holds no lag that a
    // switch back (a new estimate, a new budget) would make up with an early frame.
    this.due = this.whole ? now : frameDue(this.due, now, budgetMs);
    // Nor after a late frame (a refresh the system dropped): a cap only limits. On time, a frame
    // is never a whole refresh past its due time, so this keeps the average otherwise.
    if (this.refresh > 1) this.due = Math.max(this.due, now - this.refresh + 1);
    this.drawn = now;
  }
}

/** `own`: a screen without saved settings (the installer), which starts in the default palette. */
export const OpArtCanvas: React.FC<{ own?: boolean }> = ({ own }) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const physicsRef = useRef(new ShaderPhysics());
  const qualityRef = useRef(new AdaptiveQualityController());
  const renderOnceRef = useRef<(() => void) | null>(null);
  /** Starts the loop again if it stopped and may run (restore, visible again, motion back). */
  const wakeRef = useRef<(() => void) | null>(null);
  const minimizedRef = useRef(false);

  const [generation,reset]=React.useState(0);
  const theme = useSettingsStore((s) => s.settings.theme);
  const shaderIntensity = useSettingsStore((s) => s.settings.shader_intensity ?? 1.0);
  const stripeDensity = useSettingsStore((s) => s.settings.shader_stripe_density);
  // App setting or system preference: the loop below stops for either, so the redraws must too.
  const reduceMotion = useReduceMotion();
  const gameModeActive = useLimiterStore((s) => s.gameMode.active);
  // The first frame waits for the saved settings, so it never paints the default palette.
  const loaded = useSettingsStore((s) => s.loaded) || !!own;
  const rippleEvent = useAppStore((s) => s.rippleEvent);

  const frozen = shaderFrozen(reduceMotion, false, gameModeActive);
  const minimized = useWindowMinimized();

  // Minimized, the loop stops by itself (frameStep). On restore it starts again at once, with
  // the current theme, size and stage, or a frozen shader redraws its still frame.
  useEffect(() => {
    minimizedRef.current = minimized;
    if (minimized) return;
    if (frozen) renderOnceRef.current?.();
    else wakeRef.current?.();
  }, [minimized]);

  useEffect(() => {
    if (frozen) {
      physicsRef.current.snapThemeImmediate(theme);
      renderOnceRef.current?.();
    } else {
      physicsRef.current.setTheme(theme);
    }
  }, [theme, frozen]);

  useEffect(() => {
    if (!frozen) return;
    renderOnceRef.current?.();
    // Frozen: redraw once when the stage moves. Running: the loop reads it every frame,
    // so the stage rectangle no longer re-renders this component.
    return useAppStore.subscribe((s, prev) => {
      if (s.stageRect !== prev.stageRect) renderOnceRef.current?.();
    });
  }, [frozen, shaderIntensity, stripeDensity]);

  useEffect(() => {
    if (rippleEvent && !frozen) {
      physicsRef.current.triggerRipple(
        rippleEvent.x,
        rippleEvent.y,
        window.innerWidth,
        window.innerHeight,
        rippleEvent.strength
      );
    }
  }, [rippleEvent, frozen]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !loaded) return;

    const gl = canvas.getContext("webgl2", {
      alpha: false,
      antialias: false,
      depth: false,
      stencil: false,
      powerPreference: "low-power",
      preserveDrawingBuffer: true,
    });
    if (!gl) return;

    const fresh = !programs.has(gl);
    const built = programFor(gl);
    if (!built) return;
    const { prog } = built;
    // A new program: until its first frame the theme background shows (fading in after), never
    // an empty drawing buffer. A cached one (a change of `frozen`) starts at once.
    let shown = !fresh;
    if (fresh) canvas.style.opacity = "0";
    let started: (() => void) | null = null;
    let waiting = 0;
    let gone = false;
    const begin = () => {
      waiting = 0;
      if (gone) return;
      if (!built.ready()) {
        waiting = requestAnimationFrame(begin);
        return;
      }
      if (!built.ok()) {
        canvas.style.opacity = "";
        return;
      }
      started = start();
    };

    const start = () => {
      const vao = gl.createVertexArray();
      gl.bindVertexArray(vao);
      gl.useProgram(prog);

      const locs = {
        uRes: gl.getUniformLocation(prog, "uRes"),
        uTime: gl.getUniformLocation(prog, "uTime"),
        uPhase: gl.getUniformLocation(prog, "uPhase"),
        uMouse: gl.getUniformLocation(prog, "uMouse"),
        uMouseVel: gl.getUniformLocation(prog, "uMouseVel"),
        uForce: gl.getUniformLocation(prog, "uForce"),
        uRipple: gl.getUniformLocation(prog, "uRipple"),
        uAttract: gl.getUniformLocation(prog, "uAttract"),
        uStage: gl.getUniformLocation(prog, "uStage"),
        uHole: gl.getUniformLocation(prog, "uHole"),
        uOutside: gl.getUniformLocation(prog, "uOutside"),
        uDensity: gl.getUniformLocation(prog, "uDensity"),
        uDuty: gl.getUniformLocation(prog, "uDuty"),
        uColA: gl.getUniformLocation(prog, "uColA"),
        uColB: gl.getUniformLocation(prog, "uColB"),
        uBg: gl.getUniformLocation(prog, "uBg"),
      };

      let currentScale = qualityRef.current.getRenderScale(window.devicePixelRatio || 1);

      const syncCanvasSize = () => {
        const cssW = window.innerWidth;
        const cssH = window.innerHeight;
        currentScale = qualityRef.current.getRenderScale(window.devicePixelRatio || 1);
        const pxW = Math.max(1, Math.round(cssW * currentScale));
        const pxH = Math.max(1, Math.round(cssH * currentScale));
        if (canvas.width !== pxW || canvas.height !== pxH) {
          canvas.width = pxW;
          canvas.height = pxH;
        }
        gl.viewport(0, 0, canvas.width, canvas.height);
      };
      syncCanvasSize();

      const drawFrame = (dt: number, isStaticFreeze: boolean) => {
        const cssW = window.innerWidth;
        const cssH = window.innerHeight;
        const phys = physicsRef.current;

        const appSt = useAppStore.getState();
        const limSt = useLimiterStore.getState();
        const setSt = useSettingsStore.getState().settings;

        phys.setTheme(setSt.theme);
        if (isStaticFreeze) {
          phys.snapThemeImmediate(setSt.theme);
          phys.force = 0;
          phys.rippleStrength = 0;
        } else {
          phys.setDragAttract(
            appSt.dragOverActive,
            appSt.urlTargetCenter.x,
            appSt.urlTargetCenter.y,
            cssW,
            cssH
          );
          phys.step(dt, limSt.stats.speed_bps, cssH);
        }

        // Convert DOM stage rect (y grows downward) into GL pixel coordinates (y grows upward!)
        const stRect = appSt.stageRect;
        const glStageX = stRect.x * currentScale;
        const glStageY = (cssH - (stRect.y + stRect.height)) * currentScale;
        const glStageW = stRect.width * currentScale;
        const glStageH = stRect.height * currentScale;

        // Brand pill cutout rect: x=20, y=17, w=24, h=16 in DOM px
        const glHoleX = 20 * currentScale;
        const glHoleY = (cssH - 33) * currentScale;
        const glHoleW = 24 * currentScale;
        const glHoleH = 16 * currentScale;

        gl.useProgram(prog);
        gl.bindVertexArray(vao);

        gl.uniform2f(locs.uRes, canvas.width, canvas.height);
        gl.uniform1f(locs.uTime, isStaticFreeze ? 12.0 : phys.time);
        gl.uniform1f(locs.uPhase, isStaticFreeze ? 0.0 : phys.phase);
        gl.uniform2f(locs.uMouse, phys.mouseX, phys.mouseY);
        gl.uniform2f(locs.uMouseVel, phys.velX, phys.velY);
        gl.uniform1f(locs.uForce, isStaticFreeze ? 0.0 : phys.force);
        gl.uniform4f(
          locs.uRipple,
          phys.rippleX,
          phys.rippleY,
          phys.rippleAge,
          isStaticFreeze ? 0.0 : phys.rippleStrength
        );
        gl.uniform3f(locs.uAttract, phys.attractX, phys.attractY, isStaticFreeze ? 0.0 : phys.attractStrength);
        gl.uniform4f(locs.uStage, glStageX, glStageY, glStageW, glStageH);
        gl.uniform4f(locs.uHole, glHoleX, glHoleY, glHoleW, glHoleH);
        gl.uniform1f(locs.uOutside, setSt.shader_intensity ?? 1.0);
        gl.uniform1f(locs.uDensity, setSt.shader_stripe_density);
        gl.uniform1f(locs.uDuty, 0.6);

        const cols = phys.currentColors;
        gl.uniform3f(locs.uColA, cols.colA.r, cols.colA.g, cols.colA.b);
        gl.uniform3f(locs.uColB, cols.colB.r, cols.colB.g, cols.colB.b);
        gl.uniform3f(locs.uBg, cols.bg.r, cols.bg.g, cols.bg.b);

        gl.drawArrays(gl.TRIANGLES, 0, 3);
        if (!shown) {
          shown = true;
          canvas.style.transition = isStaticFreeze ? "" : "opacity 240ms ease-out";
          canvas.style.opacity = "";
        }
      };

      // A still frame is drawn on two more frames: WebKit 16.4 throws away what was drawn between a
      // change of the canvas size and the next composite, and a still background would stay black.
      let again = 0;
      const drawStill = (more = 2) => {
        cancelAnimationFrame(again);
        drawFrame(0.016, true);
        again = more ? requestAnimationFrame(() => drawStill(more - 1)) : 0;
      };

      renderOnceRef.current = () => {
        syncCanvasSize();
        drawStill();
      };

      const mediaReduced = window.matchMedia("(prefers-reduced-motion: reduce)");
      const onMove = (e: PointerEvent) => {
        physicsRef.current.onPointerMove(e.clientX, e.clientY, window.innerWidth, window.innerHeight);
      };
      const onLeave = () => physicsRef.current.onPointerLeave();
      const onResize = () => {
        syncCanvasSize();
        const s = useSettingsStore.getState().settings;
        const g = useLimiterStore.getState().gameMode.active;
        if (shaderFrozen(s.reduce_motion, mediaReduced.matches, g)) {
          drawStill();
        }
      };
      const onFocus = () => qualityRef.current.onFocus();
      const onBlur = () => qualityRef.current.onBlur();

      window.addEventListener("pointermove", onMove, { passive: true });
      window.addEventListener("pointerleave", onLeave, { passive: true });
      window.addEventListener("resize", onResize, { passive: true });
      window.addEventListener("focus", onFocus);
      window.addEventListener("blur", onBlur);

      let rafId = 0;
      let lastTs = performance.now();
      const pacer = new FramePacer();

      const loop = (now: number) => {
        const s = useSettingsStore.getState().settings;
        const g = useLimiterStore.getState().gameMode.active;
        // Read on every frame: a new setting applies at the next refresh, with no new setup.
        const budgetMs = frameBudget(qualityRef.current, s.background_fps);
        const step = frameStep({
          frozen: shaderFrozen(s.reduce_motion, mediaReduced.matches, g),
          minimized: minimizedRef.current,
          hidden: document.hidden,
          due: pacer.isDue(now, budgetMs),
        });

        if (step === "freeze") {
          rafId = 0;
          drawStill();
          return;
        }
        if (step === "stop") {
          rafId = 0;
          return;
        }

        rafId = requestAnimationFrame(loop);

        if (step === "wait") {
          if (document.hidden) lastTs = now;
          return;
        }

        const dt = (now - lastTs) / 1000;
        lastTs = now;
        pacer.drew(now, budgetMs);

        const t0 = performance.now();
        drawFrame(dt, false);
        const cpuDrawMs = performance.now() - t0;
        if (qualityRef.current.recordFrameTimeMs(cpuDrawMs + dt * 1000 * 0.15)) {
          syncCanvasSize();
        }
      };

      const s0 = useSettingsStore.getState().settings;
      const g0 = useLimiterStore.getState().gameMode.active;
      if (shaderFrozen(s0.reduce_motion, mediaReduced.matches, g0)) {
        drawStill();
      } else {
        rafId = requestAnimationFrame(loop);
      }

      const onVisChange = () => {
        if (!document.hidden && rafId === 0 && !minimizedRef.current) {
          const s = useSettingsStore.getState().settings;
          const g = useLimiterStore.getState().gameMode.active;
          if (!shaderFrozen(s.reduce_motion, mediaReduced.matches, g)) {
            cancelAnimationFrame(again);
            lastTs = performance.now();
            pacer.reset();
            rafId = requestAnimationFrame(loop);
          }
        }
      };
      wakeRef.current = onVisChange;
      const lost=(e:Event)=>{e.preventDefault();cancelAnimationFrame(rafId);rafId=0;renderOnceRef.current=null;programs.delete(gl)};
      const restored=()=>reset(n=>n+1);
      canvas.addEventListener("webglcontextlost",lost);
      canvas.addEventListener("webglcontextrestored",restored);
      mediaReduced.addEventListener("change",onVisChange);
      document.addEventListener("visibilitychange", onVisChange);

      return () => {
        wakeRef.current = null;
        // A stale renderOnce must not draw with this setup's deleted VAO.
        renderOnceRef.current = null;
        if (rafId) cancelAnimationFrame(rafId);
        cancelAnimationFrame(again);
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerleave", onLeave);
        window.removeEventListener("resize", onResize);
        window.removeEventListener("focus", onFocus);
        window.removeEventListener("blur", onBlur);
        document.removeEventListener("visibilitychange", onVisChange);
        canvas.removeEventListener("webglcontextlost",lost);
        canvas.removeEventListener("webglcontextrestored",restored);
        mediaReduced.removeEventListener("change",onVisChange);
        // Already gone after a lost context.
        if (gl.isVertexArray(vao)) gl.deleteVertexArray(vao);
      };
    };
    // The first status query waits while the GPU process still creates the context and loads
    // the shader compiler (cold start): asking 600 ms later took the block from 210–280 ms to
    // 0–65 ms (Vite dev, Edge with D3D11). A cached program needs no wait.
    const first = window.setTimeout(begin, fresh ? 600 : 0);
    return () => {
      gone = true;
      window.clearTimeout(first);
      cancelAnimationFrame(waiting);
      started?.();
      canvas.style.opacity = "";
    };
  }, [frozen,generation,loaded]);

  return (
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      style={{
        position: "fixed",
        inset: 0,
        width: "100vw",
        height: "100vh",
        zIndex: 0,
        pointerEvents: "none",
        display: "block",
      }}
    />
  );
};
