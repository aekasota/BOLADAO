/**
 * DOM event `phone-panel`: the desktop asks the phone panel to open.
 * `deviceId` is the conversation id (`device_id`); `ref` is the item to show in it.
 * Both are optional: without them the panel opens on its current view.
 */
export type PhonePanelDetail = { deviceId?: string; ref?: string };

export function openPhonePanel(detail: PhonePanelDetail = {}) {
  window.dispatchEvent(new CustomEvent<PhonePanelDetail>("phone-panel", { detail }));
}
