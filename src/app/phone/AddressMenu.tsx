import React, { useState } from "react";
import { Check, ChevronDown, Network } from "../../ui/icons";
import { Popover } from "../../ui/Primitives";
import { Tooltip } from "../../ui/Tooltip";

/** Network address to open the connection on, when the computer has more than one. */
export function AddressMenu({
  addresses,
  value,
  onChange,
  disabled,
  label,
  compact,
}: {
  addresses: string[];
  value: string;
  onChange: (address: string) => void;
  disabled: boolean;
  label: string;
  /** A 28 px icon button in the connection strip, which has no room for the address in any
   *  language; the tooltip and the list name it. Without it, the 36 px field of the empty state. */
  compact?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const list = React.useRef<HTMLDivElement>(null);
  const focus = (index: number) => {
    const rows = list.current?.querySelectorAll<HTMLButtonElement>('[role="option"]');
    rows?.[(index + rows.length) % rows.length]?.focus();
  };
  const name = label + " · " + value;
  const keys = (event: React.KeyboardEvent) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      setOpen(true);
    }
  };
  const trigger = compact ? (
    <Tooltip content={name}>
      <Popover.Trigger asChild>
        <button
          type="button"
          className="phone-icon phone-icon-28 phone-address-icon"
          aria-label={name}
          disabled={disabled}
          onKeyDown={keys}
        >
          <Network size={14} aria-hidden />
        </button>
      </Popover.Trigger>
    </Tooltip>
  ) : (
    <Popover.Trigger asChild>
      <button type="button" className="op-input phone-address" aria-label={name} disabled={disabled} onKeyDown={keys}>
        <Network size={15} aria-hidden />
        <span className="font-mono-num">{value}</span>
        <ChevronDown size={14} aria-hidden />
      </button>
    </Popover.Trigger>
  );
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      {trigger}
      <Popover.Portal>
        <Popover.Content
          className="op-panel phone-address-menu"
          aria-label={label}
          side="bottom"
          align="end"
          sideOffset={5}
          collisionPadding={10}
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            focus(addresses.indexOf(value));
          }}
        >
          <div role="listbox" ref={list} aria-label={label}>
            {addresses.map((address, i) => (
              <button
                key={address}
                type="button"
                role="option"
                className="lang-pop-row"
                aria-selected={address === value}
                data-selected={address === value}
                tabIndex={address === value ? 0 : -1}
                onKeyDown={(event) => {
                  const next = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: addresses.length - 1 };
                  if (Object.hasOwn(next, event.key)) {
                    event.preventDefault();
                    focus(next[event.key as keyof typeof next]);
                  }
                }}
                onClick={() => {
                  onChange(address);
                  setOpen(false);
                }}
              >
                <Network size={14} aria-hidden />
                <span className="font-mono-num">{address}</span>
                <Check className="lang-pop-check" size={15} aria-hidden />
              </button>
            ))}
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
