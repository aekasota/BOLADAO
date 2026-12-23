import React, { useState } from "react";

/** What the app keeps itself. The page may not load anything from a site (CSP), so its address would show as a broken image. */
const KEPT = /^(https?:\/\/boladaomedia\.localhost\/|boladaomedia:|data:|blob:)/;

type Props = Omit<React.ImgHTMLAttributes<HTMLImageElement>, "src" | "alt" | "onError"> & {
  src: string | null | undefined;
  /** Shown while there is no cover, or when its file is gone. */
  children?: React.ReactNode;
};

export const Cover: React.FC<Props> = ({ src, children, ...img }) => {
  const [gone, setGone] = useState<string | null>(null);
  if (!src || src === gone || !KEPT.test(src)) return <>{children}</>;
  return <img {...img} alt="" src={src} onError={() => setGone(src)} />;
};
