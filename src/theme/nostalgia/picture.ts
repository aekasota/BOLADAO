/// <reference types="vite/client" />
import { create } from "zustand";
import hill from "./hill.webp";

/** The desktop picture: a photo of the person's own, kept on this PC only, or the hill that comes with the theme. */
const NAME_KEY = "boladao.nostalgia.wallpaper";
const DATABASE = "boladao.nostalgia";
const STORE = "pictures";
const OWN = "own";

const MAX_WIDTH = 2560;
/** Past this no browser canvas is safe; only a very tall strip gets here. */
const MAX_HEIGHT = 8192;

/** The size a photo is kept at: never enlarged, never past the limits, same proportions. */
export function fit(width: number, height: number) {
  const scale = Math.min(1, MAX_WIDTH / width, MAX_HEIGHT / height);
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

export type PictureError = "invalid" | "storage";

interface Picture {
  url: string | null;
  /** File name of the person's photo; null while the hill is up. */
  name: string | null;
  busy: boolean;
  error: PictureError | null;
}
export const usePicture = create<Picture>(() => ({ url: null, name: null, busy: false, error: null }));

function database(): Promise<IDBDatabase> {
  return new Promise((done, fail) => {
    const request = indexedDB.open(DATABASE, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onsuccess = () => done(request.result);
    request.onerror = () => fail(request.error);
  });
}
/** Settles when the change is on disk, not when it was accepted. */
async function stored<T>(mode: IDBTransactionMode, act: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await database();
  try {
    return await new Promise<T>((done, fail) => {
      const work = db.transaction(STORE, mode);
      const request = act(work.objectStore(STORE));
      work.oncomplete = () => done(request.result);
      work.onerror = work.onabort = () => fail(work.error);
    });
  } finally {
    db.close();
  }
}

/** Swaps the picture once the new one is decoded, so the desktop never goes blank in between. */
async function show(url: string, name: string | null) {
  const image = new Image();
  image.src = url;
  await image.decode();
  const before = usePicture.getState().url;
  usePicture.setState({ url, name });
  if (before) URL.revokeObjectURL(before);
}
async function showOwn(photo: Blob, name: string) {
  const url = URL.createObjectURL(photo);
  try {
    await show(url, name);
  } catch (error) {
    URL.revokeObjectURL(url);
    throw error;
  }
}

let loading: Promise<void> | undefined;
/** Puts up the saved picture. The first call does the work; the theme coming back finds it ready. */
export function loadPicture() {
  return (loading ??= (async () => {
    const name = localStorage.getItem(NAME_KEY);
    if (name !== null)
      try {
        const own = await stored<Blob | undefined>("readonly", (s) => s.get(OWN));
        if (own) return await showOwn(own, name);
      } catch {
        // A photo that no longer opens: the hill takes its place.
      }
    await show(hill, null);
  })().catch(() => undefined));
}

/** At most 2560 px wide, upright, as a JPEG; what was see-through takes the plain desktop blue. */
async function shrink(file: Blob): Promise<Blob> {
  const photo = await createImageBitmap(file);
  try {
    const { width, height } = fit(photo.width, photo.height);
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const pen = canvas.getContext("2d");
    if (!pen) throw new Error("canvas");
    pen.fillStyle = "#004E98";
    pen.fillRect(0, 0, width, height);
    pen.imageSmoothingQuality = "high";
    pen.drawImage(photo, 0, 0, width, height);
    const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/jpeg", 0.92));
    if (!blob) throw new Error("canvas");
    return blob;
  } finally {
    photo.close();
  }
}

async function change(work: () => Promise<PictureError | null>) {
  if (usePicture.getState().busy) return;
  usePicture.setState({ busy: true, error: null });
  let error: PictureError | null = "storage";
  try {
    error = await work();
  } catch {
    // Storage is what can still fail inside: the picture on screen has not changed.
  }
  usePicture.setState({ busy: false, error });
}

export const choosePicture = (file: File) =>
  change(async () => {
    let photo: Blob;
    try {
      photo = await shrink(file);
    } catch {
      return "invalid";
    }
    await stored("readwrite", (s) => s.put(photo, OWN));
    localStorage.setItem(NAME_KEY, file.name);
    await showOwn(photo, file.name);
    return null;
  });

export const resetPicture = () =>
  change(async () => {
    localStorage.removeItem(NAME_KEY);
    await stored("readwrite", (s) => s.delete(OWN));
    await show(hill, null);
    return null;
  });
