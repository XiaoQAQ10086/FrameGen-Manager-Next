import { call, toast } from './core.js';
import { t } from './l10n.js';

export function hotkeyLabel(vk) {
  const value = Number(vk);
  if (!Number.isFinite(value) || value <= 0) return 'Home';
  const names = {
    0x08: 'Backspace', 0x09: 'Tab', 0x0d: 'Enter', 0x1b: 'Esc', 0x20: 'Space',
    0x21: 'PageUp', 0x22: 'PageDown', 0x23: 'End', 0x24: 'Home', 0x25: 'Left',
    0x26: 'Up', 0x27: 'Right', 0x28: 'Down', 0x2d: 'Insert', 0x2e: 'Delete',
  };
  if (names[value]) return names[value];
  if (value >= 0x70 && value <= 0x7b) return `F${value - 0x6f}`;
  if ((value >= 65 && value <= 90) || (value >= 48 && value <= 57)) return String.fromCharCode(value);
  return `VK ${value}`;
}

export function keyToVirtualKey(event) {
  const key = event.key;
  if (/^[a-zA-Z]$/.test(key)) return key.toUpperCase().charCodeAt(0);
  if (/^[0-9]$/.test(key)) return key.charCodeAt(0);
  if (/^F([1-9]|1[0-2])$/.test(key)) return 0x70 + Number(key.slice(1)) - 1;
  return {
    Backspace: 0x08,
    Tab: 0x09,
    Enter: 0x0d,
    Escape: 0x1b,
    ' ': 0x20,
    PageUp: 0x21,
    PageDown: 0x22,
    End: 0x23,
    Home: 0x24,
    ArrowLeft: 0x25,
    ArrowUp: 0x26,
    ArrowRight: 0x27,
    ArrowDown: 0x28,
    Insert: 0x2d,
    Delete: 0x2e,
  }[key] || null;
}

export function startHotkeyRecording({ detail, game, onApplied, onFinish }) {
  const button = detail?.querySelector('[data-action="record-hotkey"]');
  const buttonText = button?.textContent || t('dlss5RecordHotkey');
  if (button) {
    button.textContent = t('dlss5Recording');
    button.disabled = true;
  }
  let done = false;
  const finish = () => {
    if (done) return;
    done = true;
    window.removeEventListener('keydown', handler, true);
    if (button) {
      button.textContent = buttonText;
      button.disabled = false;
    }
    onFinish?.();
  };
  const handler = async (event) => {
    event.preventDefault();
    event.stopPropagation();
    event.stopImmediatePropagation?.();
    window.removeEventListener('keydown', handler, true);
    if (event.key === 'Escape') {
      finish();
      return;
    }
    const virtualKey = keyToVirtualKey(event);
    if (!virtualKey) {
      finish();
      toast(t('smUnknown'), 'warn');
      return;
    }
    try {
      const reply = await call('dlss5.setHotkey', {
        targetDir: game.targetDirectory,
        virtualKey,
        exePath: game.renderExe,
      });
      await onApplied?.(virtualKey, reply);
      if (reply.queued) {
        toast(t('dlss5HotkeyQueued'), 'warn');
      } else if (reply.deferred) {
        toast(t('dlss5HotkeyDeferred'), 'warn');
      } else {
        toast(t('dlss5HotkeySaved', { key: hotkeyLabel(virtualKey) }));
      }
    } catch (error) {
      toast(error.message, 'error');
    } finally {
      finish();
    }
  };
  window.addEventListener('keydown', handler, true);
  return finish;
}
