import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, Smartphone, X } from "lucide-react";
import { useLang } from "../i18n";
import { bytes } from "../mobile/api";
import { Button } from "../ui/Primitives";
import { Tooltip } from "../ui/Tooltip";
import { FileName } from "./phone/FileName";
import { actionError, count, phoneText, type PhoneKey } from "./phone/text";
import "./phone/phone.css";

/**
 * Review before sending files to the phone: in the conversation it takes
 * the composer's place; in the Workshop it sits in its dialog. `select([])` closes it.
 */
export function ShareSelection({
  paths,
  select,
  device,
  edit,
}: {
  paths: string[];
  select: (paths: string[]) => void;
  device: string;
  edit?: () => void;
}) {
  const lang = useLang();
  const t = phoneText(lang);
  const [review, reviewed] = useState<{ paths: string[]; sizes: (number | null)[] }>();
  const [busy, lock] = useState(false);
  const [error, fail] = useState<PhoneKey | "">("");
  useEffect(() => {
    let alive = true;
    fail("");
    if (paths.length <= 100)
      void invoke<(number | null)[]>("share_sizes", { paths })
        .then((sizes) => {
          if (alive) reviewed({ paths, sizes });
        })
        .catch(() => {
          if (alive) fail("shareFailed");
        });
    return () => {
      alive = false;
    };
  }, [paths]);
  const sizes = review?.paths === paths ? review.sizes : undefined;
  const ready = sizes?.length === paths.length && !sizes.includes(null);
  const total = sizes?.reduce<number>((a, b) => a + (b ?? 0), 0) ?? 0;
  const name = (path: string) => path.split(/[\\/]/).pop() ?? path;
  return (
    <div className="phone-share">
      <strong>
        {count(t, "shareTitleOne", "shareTitleMany", paths.length, { size: ready ? bytes(total, lang) : "…" })}
      </strong>
      <div className="phone-share-rows">
        {paths.map((path, i) => (
          <div key={path} className="phone-share-row">
            <Tooltip content={path}>
              <FileName name={name(path)} />
            </Tooltip>
            <span className="phone-file-size">
              {sizes?.[i] === null ? t("shareUnavailable") : sizes?.[i] !== undefined ? bytes(sizes[i]!, lang) : "…"}
            </span>
            <button
              type="button"
              className="phone-icon"
              disabled={busy}
              aria-label={t("shareRemove", { name: name(path) })}
              onClick={() => select(paths.filter((_, j) => j !== i))}
            >
              <X size={13} aria-hidden />
            </button>
          </div>
        ))}
      </div>
      {paths.length > 100 && (
        <p className="phone-card-error" role="alert">
          <AlertCircle size={13} aria-hidden />
          <span>{t("shareTooMany")}</span>
        </p>
      )}
      {error && (
        <p className="phone-card-error" role="alert">
          <AlertCircle size={13} aria-hidden />
          <span>{t(error)}</span>
        </p>
      )}
      <div className="phone-sheet-actions">
        {edit && (
          <Button size="sm" disabled={busy} onClick={edit}>
            {t("openInWorkshop")}
          </Button>
        )}
        <Button size="sm" disabled={busy} onClick={() => select([])}>
          {t("cancel")}
        </Button>
        <Button
          size="sm"
          variant="primary"
          disabled={busy || !ready}
          onClick={async () => {
            lock(true);
            fail("");
            try {
              await invoke("exchange_action", { action: "share", device, paths });
              select([]);
            } catch (e) {
              // The error code says what happened; an unknown one keeps the generic hint.
              const key = actionError(e);
              fail(key === "unknownError" ? "shareFailed" : key);
            } finally {
              lock(false);
            }
          }}
        >
          <Smartphone size={14} aria-hidden />
          {t("shareSend")}
        </Button>
      </div>
    </div>
  );
}
