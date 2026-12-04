(() => {
    const storageKey = 'qlidoc.color-scheme';
    const appearanceSelect = '.site-header .appearance select';
    const searchInput = '.search-form input#query';
    const scheme = document.querySelector('meta[name="color-scheme"]');
    const setScheme = (value) => {
        const setting = value === 'light' || value === 'dark' ? value : 'system';
        scheme.content = setting === 'system' ? 'light dark' : setting;
        const select = document.querySelector(appearanceSelect);
        if (select) select.value = setting;
    };

    try {
        setScheme(localStorage.getItem(storageKey));
    } catch {
        // The system setting still applies if storage is unavailable.
    }

    function setupTheme() {
        const select = document.querySelector(appearanceSelect);
        setScheme(scheme.content);
        select.addEventListener('change', () => {
            setScheme(select.value);
            try {
                if (select.value === 'system') {
                    localStorage.removeItem(storageKey);
                } else {
                    localStorage.setItem(storageKey, select.value);
                }
            } catch {
                // Keep the selected scheme for this page.
            }
        });
        const system = matchMedia('(prefers-color-scheme: dark)');
        const refresh = () => {
            select.options[0].textContent = system.matches ? 'System (dark)' : 'System (light)';
        };
        refresh();
        system.addEventListener('change', refresh);
        window.addEventListener('storage', (event) => {
            if (event.key === storageKey || event.key === null) setScheme(event.newValue);
        });
    }

    function setupSearch() {
        const searchLink = document.querySelector('[data-search-link]');
        const input = document.querySelector(searchInput);
        searchLink.setAttribute('aria-keyshortcuts', '/');
        document.addEventListener('keydown', (event) => {
            if (event.key !== '/' || event.defaultPrevented || event.repeat || event.isComposing ||
                event.keyCode === 229 || event.altKey || event.ctrlKey || event.metaKey ||
                event.target.closest?.('input, textarea, select, [contenteditable], [role="textbox"]')) {
                return;
            }
            event.preventDefault();
            if (input) input.focus();
            else location.assign(searchLink.href + '#query');
        });

        if (!input) return;
        const form = input.form;
        const language = form.elements.language;
        const status = document.querySelector('.search-status');
        const results = document.querySelector('.results');
        const normalize = (text) => text.normalize('NFC').toLowerCase().replace(/\s+/g, ' ');
        const entries = Array.from(document.querySelectorAll('.result'), (row) => {
            const path = normalize(row.querySelector('a').textContent);
            return {
                row,
                names: [path, path.split(/::|\./).at(-1)],
                text: normalize([row.dataset.kind, ...Array.from(
                    row.querySelectorAll('a, .result-signature, p'), (element) => element.textContent
                )].join(' ')),
            };
        });

        function nearName(term, name) {
            const query = Array.from(term);
            const candidate = Array.from(name);
            if (query.length < 4 || Math.abs(query.length - candidate.length) > 1) return false;
            let queryIndex = 0;
            let nameIndex = 0;
            while (queryIndex < query.length && query[queryIndex] === candidate[nameIndex]) {
                queryIndex += 1;
                nameIndex += 1;
            }
            if (query.length >= candidate.length) queryIndex += 1;
            if (candidate.length >= query.length) nameIndex += 1;
            if (query.slice(queryIndex).join('') === candidate.slice(nameIndex).join('')) return true;
            return query.length === candidate.length &&
                query[queryIndex - 1] === candidate[nameIndex] &&
                query[queryIndex] === candidate[nameIndex - 1] &&
                query.slice(queryIndex + 1).join('') === candidate.slice(nameIndex + 1).join('');
        }

        function update() {
            const query = normalize(input.value.trim());
            const terms = (query.match(/"[^"]+"|[^ "\s]+/g) ?? [])
                .map((term) => ({ phrase: term.startsWith('"'), value: term.replace(/^"|"$/g, '') }));
            const exact = [];
            const other = [];
            let matches = 0;
            for (const { row, names, text } of entries) {
                const visible = (!language.value || row.dataset.language === language.value) &&
                    terms.every(({ phrase, value }) => text.includes(value) ||
                        (!phrase && names.some((name) => nearName(value, name))));
                row.hidden = !visible;
                if (visible) matches += 1;
                const group = visible && terms.some(({ value }) => names.includes(value)) ? exact : other;
                group.push(row);
            }
            // Each group retains the generated index order, even after a query changes.
            let next = results.firstElementChild;
            for (const row of exact.concat(other)) {
                if (row === next) next = row.nextElementSibling;
                else results.insertBefore(row, next);
            }
            status.textContent = matches === 0 ? 'No matching declarations.' :
                `${matches} ${matches === 1 ? 'declaration' : 'declarations'}`;
        }

        input.addEventListener('input', (event) => {
            if (!event.isComposing) update();
        });
        input.addEventListener('compositionend', update);
        language.addEventListener('change', update);
        form.addEventListener('submit', (event) => {
            event.preventDefault();
            update();
        });
        update();
    }

    function setupCopy() {
        const timers = new WeakMap();
        async function copy(button) {
            const actions = button.closest('.item-actions');
            if (!actions) return;
            const pageLink = actions.dataset.itemLink;
            let text = actions.dataset.itemPath;
            if (button.getAttribute('command') === '--copy-link') {
                const fragment = pageLink.slice(pageLink.indexOf('#'));
                text = location.protocol === 'file:' ? pageLink : new URL(fragment, location.href).href;
            }
            const status = button.nextElementSibling;
            const manual = actions.querySelector('.manual-copy');
            const input = manual.querySelector('input');
            clearTimeout(timers.get(button));
            status.textContent = '';
            try {
                await navigator.clipboard.writeText(text);
                if (manual.contains(document.activeElement)) button.focus({ preventScroll: true });
                manual.hidden = true;
                status.textContent = 'Copied';
            } catch {
                manual.hidden = false;
                input.value = text;
                input.focus({ preventScroll: true });
                input.select();
                status.textContent = 'Text selected for copying';
            }
            timers.set(button, setTimeout(() => { status.textContent = ''; }, 2400));
        }

        if ('CommandEvent' in window) {
            document.addEventListener('command', (event) => {
                if (event.command === '--copy-path' || event.command === '--copy-link') copy(event.source);
            }, true);
        } else {
            document.addEventListener('click', (event) => {
                if (event.defaultPrevented) return;
                const button = event.target.closest('.item-actions button[command]');
                if (button) copy(button);
            });
        }
    }

    document.addEventListener('DOMContentLoaded', () => {
        setupTheme();
        setupSearch();
        setupCopy();
        for (const element of document.querySelectorAll('[data-enhance]')) element.hidden = false;
        const modules = document.querySelector('.module-disclosure');
        if (modules) {
            const narrow = matchMedia('(max-width: 46rem)');
            const update = () => { modules.open = !narrow.matches; };
            update();
            narrow.addEventListener('change', update);
        }
        if (location.hash === '#query') document.querySelector(searchInput)?.focus();
    });
})();
