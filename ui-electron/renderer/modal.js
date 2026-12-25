const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]):not([tabindex="-1"]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** Keeps body.modal-open in sync with active overlays (avoids costly body:has() invalidations). */
function syncModalOpen() {
  const hasOverlay = Boolean(document.querySelector('#modal-root .overlay:not(.closing)'));
  document.body.classList.toggle('modal-open', hasOverlay);
}

/** Mounts a modal overlay with backdrop/Escape handling, focus trapping, and focus restoration. */
export function openModal({ html, closeOnBackdrop = true, canClose = () => true, onClose } = {}) {
  const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const overlay = document.createElement('div');
  overlay.className = 'overlay';
  overlay.innerHTML = html || '';

  let closed = false;
  const onKey = (event) => {
    const root = document.querySelector('#modal-root');
    if (root && root.lastElementChild !== overlay) return;
    if (event.key === 'Escape') {
      if (canClose()) close();
      return;
    }
    if (event.key === 'Tab') {
      const focusable = [...overlay.querySelectorAll(FOCUSABLE)]
        .filter((el) => el.offsetParent !== null);
      if (!focusable.length) {
        event.preventDefault();
        return;
      }
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey) {
        if (document.activeElement === first || !overlay.contains(document.activeElement)) {
          event.preventDefault();
          last.focus();
        }
      } else if (document.activeElement === last || !overlay.contains(document.activeElement)) {
        event.preventDefault();
        first.focus();
      }
    }
  };
  const close = () => {
    if (closed) return;
    closed = true;
    document.removeEventListener('keydown', onKey);
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
    if (reduced || !overlay.isConnected) {
      overlay.remove();
      syncModalOpen();
    } else {
      overlay.classList.add('closing');
      syncModalOpen();
      setTimeout(() => overlay.remove(), 145);
    }
    if (previousFocus?.isConnected) previousFocus.focus();
    onClose?.();
  };

  overlay.addEventListener('click', (event) => {
    if (event.target === overlay && closeOnBackdrop && canClose()) close();
  });
  document.addEventListener('keydown', onKey);
  document.querySelector('#modal-root')?.appendChild(overlay);
  syncModalOpen();
  const initialFocus = overlay.querySelector(FOCUSABLE);
  if (initialFocus instanceof HTMLElement) {
    initialFocus.focus({ preventScroll: true });
  }
  return { overlay, close };
}
