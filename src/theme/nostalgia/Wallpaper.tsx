import { useEffect, useState } from "react";
import { reducesMotionNow } from "../../app/motion";
import { loadPicture, usePicture } from "./picture";

/** The desktop picture, over the plain blue of ambience.css. It fades in if it was not there yet. */
export function DesktopPicture({ arriving = false }) {
  const url = usePicture((s) => s.url);
  const [fades] = useState(() => (arriving || !url) && !reducesMotionNow());
  useEffect(() => void loadPicture(), []);
  return url && <i className="nos-picture" data-fades={fades || undefined} style={{ backgroundImage: `url("${url}")` }} />;
}

/** The desktop behind the app. */
export function Wallpaper() {
  return (
    <div className="nos-wallpaper" aria-hidden="true">
      <DesktopPicture arriving />
    </div>
  );
}
