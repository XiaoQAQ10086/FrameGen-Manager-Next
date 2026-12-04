/** Mounts a modal overlay with backdrop/Escape handling and focus restoration. */
export function openModal({ html, closeOnBackdrop = true, canClose = () => true, onClose } = {}) {
  const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const overlay = document.createElement('div');
  overlay.className = 'overlay';
  overlay.innerHTML = html || '';

  let closed = false;
  const onKey = (event) => {
    if (event.key === 'Escape' && canClose()) close();
  };
  const close = () => {
    if (closed) return;
    closed = true;
    document.removeEventListener('keydown', onKey);
    overlay.remove();
    previousFocus?.focus?.();
    onClose?.();
  };

  overlay.addEventListener('click', (event) => {
    if (event.target === overlay && closeOnBackdrop && canClose()) close();
  });
  document.addEventListener('keydown', onKey);
  document.querySelector('#modal-root')?.appendChild(overlay);
  return { overlay, close };
}
