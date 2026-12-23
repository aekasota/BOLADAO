// Metadata values and file-name rules with no React: the Workshop, Download, the Library and the
// tests import these without loading the Workshop's components.

export const emptyTags = {
  title: "",
  artist: "",
  album_artist: "",
  album: "",
  year: "",
  genre: "",
  track: "",
  cover: null as string | null,
  crop: null as [number, number, number] | null,
  clear_tags: [] as string[],
};
export type Tags = typeof emptyTags;
/** A link edit: the tags plus the output name. */
export const emptyEdit = { ...emptyTags, name: "" };
export type Edit = typeof emptyEdit;

/** A file name without extension that Windows accepts: reserved characters and names are made safe. */
export const safeStem = (name: string) => {
  const value = name.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_").replace(/^[ .]+|[ .]+$/g, "");
  return /^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(value) ? "_" + value : value;
};
