let openWrap = null;
let openMenu = null;
let closingMenu = null;
let closingTimer = null;

function flushClosingMenu() {
  if (closingTimer) {
    clearTimeout(closingTimer);
    closingTimer = null;
  }
  if (closingMenu) {
    closingMenu.classList.remove('closing', 'open');
    closingMenu.remove();
    closingMenu = null;
  }
}

function closeOpen({ restoreFocus = false, instant = false } = {}) {
  const trigger = openWrap?.querySelector('.select-trigger');
  const menu = openMenu;
  openWrap?.classList.remove('open');
  trigger?.setAttribute('aria-expanded', 'false');
  openWrap = null;
  openMenu = null;
  if (menu) {
    flushClosingMenu();
    const reduced = instant
      || Boolean(window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches);
    if (reduced) {
      menu.classList.remove('open', 'closing');
      menu.remove();
    } else {
      menu.classList.remove('open');
      menu.classList.add('closing');
      closingMenu = menu;
      closingTimer = setTimeout(() => {
        menu.classList.remove('closing');
        menu.remove();
        if (closingMenu === menu) closingMenu = null;
        closingTimer = null;
      }, 140);
    }
  }
  if (restoreFocus && trigger?.isConnected) trigger.focus();
}

function positionMenu(trigger, menu) {
  const rect = trigger.getBoundingClientRect();
  const estimatedHeight = Math.min(260, Math.max(44, menu.scrollHeight || 260));
  const below = rect.bottom + 6;
  const openBelow = below + estimatedHeight <= window.innerHeight;
  const top = openBelow
    ? below
    : Math.max(8, rect.top - estimatedHeight - 6);
  const minimum = trigger.closest('.select-wrap-lang') ? 160 : 120;
  const width = Math.max(minimum, rect.width);
  menu.dataset.placement = openBelow ? 'bottom' : 'top';
  menu.style.position = 'fixed';
  menu.style.left = `${Math.max(8, Math.min(rect.left, window.innerWidth - width - 8))}px`;
  menu.style.top = `${top}px`;
  menu.style.width = `${width}px`;
}

function syncTrigger(select, trigger) {
  const selected = select.selectedIndex >= 0 ? select.options[select.selectedIndex] : null;
  trigger.textContent = selected?.textContent ?? '—';
  trigger.disabled = select.disabled;
}

function buildMenu(select, trigger, menu) {
  menu.replaceChildren();
  const fragment = document.createDocumentFragment();
  Array.from(select.options).forEach((option, index) => {
    const item = document.createElement('button');
    item.type = 'button';
    item.className = `select-option${index === select.selectedIndex ? ' selected' : ''}`;
    item.textContent = option.textContent;
    item.disabled = option.disabled;
    item.setAttribute('role', 'option');
    item.setAttribute('aria-selected', String(index === select.selectedIndex));
    item.addEventListener('click', (event) => {
      event.stopPropagation();
      if (option.disabled) return;
      select.value = option.value;
      select.dispatchEvent(new Event('change', { bubbles: true }));
      closeOpen();
      trigger.focus();
    });
    fragment.appendChild(item);
  });
  menu.appendChild(fragment);
}

function refresh(select, trigger, menu) {
  syncTrigger(select, trigger);
  if (openMenu === menu) buildMenu(select, trigger, menu);
}

export function enhanceSelect(select) {
  if (select.dataset.customSelect === '1') return;

  select.dataset.customSelect = '1';
  select.tabIndex = -1;
  select.setAttribute('aria-hidden', 'true');
  const existingWrap = select.parentElement?.classList.contains('select-wrap') ? select.parentElement : null;
  const wrap = existingWrap || document.createElement('div');
  if (!existingWrap) {
    wrap.className = 'select-wrap';
    select.parentNode.insertBefore(wrap, select);
    wrap.appendChild(select);
  }
  if (select.classList.contains('lang-select')) wrap.classList.add('select-wrap-lang');

  const trigger = document.createElement('button');
  trigger.type = 'button';
  trigger.className = 'select-trigger';
  trigger.setAttribute('aria-haspopup', 'listbox');
  trigger.setAttribute('aria-expanded', 'false');
  const ariaLabel = select.getAttribute('aria-label');
  if (ariaLabel) trigger.setAttribute('aria-label', ariaLabel);

  const menu = document.createElement('div');
  menu.className = 'select-menu';
  menu.setAttribute('role', 'listbox');
  wrap.appendChild(trigger);

  const openAndFocus = (focusMenu = false) => {
    flushClosingMenu();
    closeOpen({ instant: true });
    buildMenu(select, trigger, menu);
    menu.classList.remove('closing', 'open');
    document.body.appendChild(menu);
    positionMenu(trigger, menu);
    openWrap = wrap;
    openMenu = menu;
    wrap.classList.add('open');
    trigger.setAttribute('aria-expanded', 'true');
    requestAnimationFrame(() => {
      if (openMenu === menu) menu.classList.add('open');
    });
    if (focusMenu) {
      const target = menu.querySelector('.select-option.selected:not(:disabled)')
        || menu.querySelector('.select-option:not(:disabled)');
      target?.focus();
    }
  };

  menu.addEventListener('keydown', (event) => {
    const items = [...menu.querySelectorAll('.select-option:not(:disabled)')];
    if (!items.length) return;
    const currentIndex = items.indexOf(document.activeElement);
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      items[(currentIndex + 1) % items.length].focus();
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      items[(currentIndex - 1 + items.length) % items.length].focus();
    } else if (event.key === 'Home') {
      event.preventDefault();
      items[0].focus();
    } else if (event.key === 'End') {
      event.preventDefault();
      items[items.length - 1].focus();
    } else if (event.key === 'Tab') {
      closeOpen();
    }
  });

  const valueDescriptor = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value');
  Object.defineProperty(select, 'value', {
    configurable: true,
    get() { return valueDescriptor.get.call(this); },
    set(value) {
      valueDescriptor.set.call(this, value);
      refresh(select, trigger, menu);
    },
  });

  const update = () => refresh(select, trigger, menu);
  new MutationObserver(update).observe(select, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ['disabled'],
  });

  trigger.addEventListener('click', (event) => {
    event.stopPropagation();
    if (select.disabled) return;
    if (openWrap === wrap) {
      closeOpen();
      return;
    }
    openAndFocus(false);
  });

  trigger.addEventListener('keydown', (event) => {
    if (select.disabled) return;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      openAndFocus(true);
    }
  });

  refresh(select, trigger, menu);
}

export function enhanceSelects(root = document) {
  root.querySelectorAll?.('select:not([data-custom-select])').forEach(enhanceSelect);
}

const SKIP_OBSERVER_TAGS = new Set([
  'IMG', 'SPAN', 'B', 'I', 'SMALL', 'CODE', 'A', 'BUTTON', 'SVG', 'PATH', 'P', 'H1', 'H2', 'BR', 'HR',
]);

export function observeSelects() {
  new MutationObserver((mutations) => {
    if (openWrap && !openWrap.isConnected) closeOpen();
    for (const mutation of mutations) {
      for (const node of mutation.addedNodes) {
        if (!(node instanceof Element)) continue;
        if (SKIP_OBSERVER_TAGS.has(node.tagName)) continue;
        if (
          node.classList.contains('gcard')
          || node.classList.contains('game-list')
          || node.classList.contains('tile')
          || node.classList.contains('wall')
          || node.classList.contains('dlss-wall-scroll')
          || node.classList.contains('logs-view')
          || node.classList.contains('badges')
          || node.classList.contains('br-game-card')
          || node.classList.contains('br-result-row')
          || node.classList.contains('br-list')
          || node.classList.contains('br-scroll')
          || node.classList.contains('asset-files-drawer')
          || node.classList.contains('asset-files-list')
          || node.classList.contains('asset-file-row')
          || node.classList.contains('modal-head')
          || node.classList.contains('modal-foot')
        ) {
          continue;
        }
        if (node.tagName === 'SELECT') enhanceSelect(node);
        else enhanceSelects(node);
      }
    }
  }).observe(document.body, { childList: true, subtree: true });
}

function isInsideOpen(target) {
  return Boolean(
    (openWrap && target instanceof Node && openWrap.contains(target))
      || (openMenu && target instanceof Node && openMenu.contains(target)),
  );
}

document.addEventListener('click', (event) => {
  if (!isInsideOpen(event.target)) closeOpen();
});
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && openWrap) {
    event.preventDefault();
    event.stopImmediatePropagation();
    closeOpen({ restoreFocus: true });
  }
}, true);
window.addEventListener('resize', closeOpen);
window.addEventListener('scroll', (event) => {
  if (!openWrap) return;
  const target = event.target;
  if (openMenu && target instanceof Node && (target === openMenu || openMenu.contains(target))) return;
  if (target instanceof Node && openWrap.contains(target)) return;
  closeOpen();
}, true);
