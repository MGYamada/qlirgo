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
    for (const node of document.querySelectorAll('main .math')) {
        const tex = node.textContent;
        try {
            katex.render(tex, node, {
                displayMode: node.classList.contains('math-display'),
                output: 'htmlAndMathml',
                trust: false,
                throwOnError: true,
                maxExpand: 1000,
                maxSize: 10,
                // A definition in one equation must never change the next.
                macros: { ...macros },
            });
        } catch {
            node.textContent = tex;
            node.classList.add('math-error');
            node.title = 'Could not render this equation. Showing the TeX source.';
        }
    }
});
