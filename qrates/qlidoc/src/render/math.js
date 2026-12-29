// Typeset only the escaped math spans emitted by the Markdown parser.
document.addEventListener('DOMContentLoaded', () => {
    const macros = {
        '\\ket': '\\lvert #1\\rangle',
        '\\bra': '\\langle #1\\rvert',
        '\\braket': '\\langle #1\\mid #2\\rangle',
        '\\proj': '\\ket{#1}\\!\\bra{#1}',
        '\\adj': '{#1}^{\\dagger}',
        '\\Tr': '\\operatorname{Tr}',
    };
    const nodes = document.querySelectorAll('main .math');
    const definitions = /\\(?:[egx]?def|(?:future)?let|(?:re)?newcommand|providecommand|(?:re)?newenvironment|global|long|catcode|csname)(?![a-zA-Z])/;
    let remaining = 65536;
    let index = 0;

    function render(node) {
        const tex = node.textContent;
        try {
            if (index > 256 || tex.length > 4096 || tex.length > remaining || definitions.test(tex)) {
                throw new Error('Unsupported formula or page limit');
            }
            remaining -= tex.length;
            katex.render(tex, node, {
                displayMode: node.classList.contains('math-display'),
                output: 'htmlAndMathml',
                // Returning false can discard arguments and show just a
                // command name. Always restore the complete source instead.
                trust() { throw new Error('Untrusted command'); },
                throwOnError: true,
                maxExpand: 128,
                maxSize: 10,
                macros: { ...macros },
            });
            for (const svg of node.querySelectorAll('svg[width]')) {
                const width = svg.getAttribute('width');
                if (/^\d+(?:\.\d+)?em$/.test(width)) svg.style.width = width;
            }
        } catch {
            node.textContent = tex;
            node.classList.add('math-error');
            node.title = 'Could not render this equation. Showing the TeX source.';
        }
    }

    function batch() {
        const end = Math.min(index + 8, nodes.length);
        while (index < end) render(nodes[index++]);
        if (index < nodes.length) setTimeout(batch, 0);
    }
    batch();
});
