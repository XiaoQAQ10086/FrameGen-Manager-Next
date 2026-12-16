/** Keeps body.modal-open in sync with mounted overlays (avoids costly body:has() invalidations). */
function syncModalOpen() {
  const hasOverlay = Boolean(document.querySelector('#modal-root .overlay'));
  document.body.classList.toggle('modal-open', hasOverlay);
}

/** Mounts a modal overlay with backdrop/Escape handling and focus restoration. */
export function openModal({ html, closeOnBackdrop = true, canClose = () => true, onClose } = {}) {
  const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const overlay = document.createElement('div');
  overlay.className = 'overlay';
  overlay.innerHTML = html || '';

  let closed = false;
  const onKey = (event) => {
    if (event.key !== 'Escape' || !canClose()) return;
    const root = document.querySelector('#modal-root');
    if (root && root.lastElementChild !== overlay) return;
    close();
  };
  const close = () => {
    if (closed) return;
    closed = true;
    document.removeEventListener('keydown', onKey);
    overlay.remove();
    syncModalOpen();
    previousFocus?.focus?.();
    onClose?.();
  };

  overlay.addEventListener('click', (event) => {
    if (event.target === overlay && closeOnBackdrop && canClose()) close();
  });
  document.addEventListener('keydown', onKey);
  document.querySelector('#modal-root')?.appendChild(overlay);
  syncModalOpen();
  return { overlay, close };
}
