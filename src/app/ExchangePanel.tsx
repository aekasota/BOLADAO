import { useMemo } from "react";
import { Smartphone } from "lucide-react";
import { useLang } from "../i18n";
import type { PhoneSession } from "../lib/ipc";
import { useMobile } from "../stores/mobileStore";
import { LinkCard, LiveReceive, LiveRequests } from "./phone/cards";
import { PhoneContext } from "./phone/context";
import { phoneText } from "./phone/text";
import "./phone/phone.css";

const hasLive = (p: PhoneSession) => !!p.linkReview || p.reviews.length > 0 || (p.exchange?.batches.length ?? 0) > 0;

/**
 * Live requests of the connected phones, outside the Phones panel (the Queue's
 * "Transfers"). Same cards and states as the conversation, each acting on its own
 * phone's session. With two or more phones, each group is headed by the phone's name.
 */
export function ExchangePanel({ close }: { close?: () => void }) {
  const lang = useLang();
  const t = useMemo(() => phoneText(lang), [lang]);
  const status = useMobile();
  const phones = status.phones ?? [];
  const named = phones.length > 1;
  return (
    <div className="phone-live">
      {phones.filter(hasLive).map((phone) => (
        <PhoneContext.Provider key={phone.device} value={{ t, lang, status, phone, now: Date.now(), close: close ?? (() => {}) }}>
          {named && (
            <p className="phone-live-name">
              <Smartphone size={13} aria-hidden />
              <span>{phone.name}</span>
            </p>
          )}
          {phone.linkReview && <LinkCard live={phone.linkReview} />}
          <LiveRequests />
          {phone.exchange?.batches.map((b) => <LiveReceive key={b.request.id} batch={b} />)}
        </PhoneContext.Provider>
      ))}
    </div>
  );
}
