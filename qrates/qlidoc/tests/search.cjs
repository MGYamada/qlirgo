// Run with Playwright installed and the qlidoc and Chromium executable paths.
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const { once } = require('node:events');
const fs = require('node:fs/promises');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium, errors } = require('playwright-core');

async function launchBrowser(options) {
    try {
        return await chromium.launch(options);
    } catch (error) {
        if (!(error instanceof errors.TimeoutError)) {
            throw error;
        }
        console.warn('Chromium startup timed out. Retrying once.');
        return chromium.launch(options);
    }
}

async function checkMath(browser, qlidoc, root, files, origin) {
    const input = path.join(root, 'gates.qli');
    const site = path.join(root, 'math');
    await fs.writeFile(input, String.raw`//! State $\ket{\psi}$.

/// An invalid expression $\unknownCommand$ must not stop the next one.
///
/// $$H\ket{0}=\frac{\ket{0}+\ket{1}}{\sqrt{2}}$$
///
/// $\Tr(\proj{0})=\braket{0}{0}=1$ and $\adj{H}=H$.
pub unitary fn hadamard(q: Q<Bit>) -> Q<Bit> { h(q) }
`);
    execFileSync(qlidoc, [input, '--output-format=html', '--include-source', '--output=' + site]);
    const module = 'modules/gates.html';
    for (const [file, mime] of [
        [module, 'text/html'],
        ['assets/qlidoc.js', 'text/javascript'],
        ['assets/qlidoc.css', 'text/css'],
    ]) {
        files.set('/reference/' + file, { mime, content: await fs.readFile(path.join(site, file)) });
    }

    const local = pathToFileURL(path.join(site, module)).href;
    const page = await browser.newPage({ viewport: { width: 375, height: 812 }, colorScheme: 'dark' });
    const issues = [];
    page.on('pageerror', error => issues.push(error.message));
    await page.addInitScript(() => {
        window.violations = [];
        document.addEventListener('securitypolicyviolation', e => window.violations.push(e.violatedDirective));
    });
    await page.route(/^https?:/, route => {
        if (new URL(route.request().url()).origin === origin) return route.continue();
        issues.push(route.request().url());
        return route.abort();
    });
    for (const url of [local, origin + '/reference/' + module]) {
        await page.goto(url);
        assert.equal(await page.locator('.katex-html').count(), 4);
        assert.equal(await page.locator('.katex-mathml math').count(), 4);
        assert.equal(await page.locator('.katex-display').count(), 1);
        assert.equal(await page.locator('.math-error').textContent(), '\\unknownCommand');
        assert.ok(await page.evaluate(async () => {
            await document.fonts.ready;
            return [...document.fonts].some(font => font.family.includes('KaTeX') && font.status === 'loaded');
        }));
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
        assert.deepEqual(await page.evaluate(() => window.violations), []);
    }
    await page.goto(pathToFileURL(path.join(site, 'source/gates.html')).href);
    assert.equal(await page.locator('.katex').count(), 0);
    assert.deepEqual(await page.evaluate(() => window.violations), []);
    assert.deepEqual(issues, []);
    await page.close();

    const plain = await browser.newPage({ javaScriptEnabled: false });
    await plain.goto(local);
    assert.match(await plain.locator('.math-display').textContent(), /H\\ket\{0\}/);
    await plain.close();
}

async function checkStdlibSearch(qlidoc, executablePath, args) {
    const root = await fs.mkdtemp(path.join(await fs.realpath(os.tmpdir()), 'qlidoc-search-'));
    const output = path.join(root, 'api');
    const server = http.createServer();

    try {
        execFileSync(qlidoc, ['--stdlib', '--output-format=html', '--output=' + output], { timeout: 15000 });
        const files = new Map(await Promise.all([
            ['search.html', 'text/html'],
            ['modules/std/transform.html', 'text/html'],
            ['assets/qlidoc.js', 'text/javascript'],
            ['assets/qlidoc.css', 'text/css'],
        ].map(async ([file, mime]) => [
            '/' + file,
            { mime, content: await fs.readFile(path.join(output, file)) },
        ])));
        server.on('request', (request, response) => {
            const file = files.get(request.url);
            if (file) {
                response.writeHead(200, { 'Content-Type': file.mime + '; charset=utf-8' });
                response.end(file.content);
            } else {
                response.writeHead(404).end();
            }
        });
        server.listen(0, '127.0.0.1');
        await once(server, 'listening');
        const browser = await launchBrowser({
            executablePath,
            args,
            timeout: 60000,
            env: { ...process.env, XDG_CONFIG_HOME: root, XDG_CACHE_HOME: root },
        });
        try {
            const page = await browser.newPage();
            page.setDefaultTimeout(10000);
            await page.goto('http://127.0.0.1:' + server.address().port + '/search.html');
            const input = page.getByLabel('Search declarations');
            const language = page.getByLabel('Language');
            const links = page.locator('.result:not([hidden]) a');
            const exact = 'std::transform::qft3';
            const fuzzy = ['std::transform::qft', 'std::transform::qft2'];

            for (const query of ['qft3', exact]) {
                await input.fill(query);
                assert.deepEqual(await links.allTextContents(), [exact, ...fuzzy], query);
            }
            await input.fill('"qft3"');
            assert.deepEqual(await links.allTextContents(), [exact]);
            await input.fill('qtf3');
            assert.deepEqual(await links.allTextContents(), [exact]);
            assert.deepEqual(await language.locator('option').allTextContents(), ['All languages', 'QLI']);
            await language.selectOption('qli');
            assert.deepEqual(await links.allTextContents(), [exact]);

            await links.first().click();
            assert.equal(new URL(page.url()).hash, '#decl-qft3');
            await page.locator('#decl-qft3:target').waitFor();
            await checkMath(browser, qlidoc, root, files, new URL(page.url()).origin);
        } finally {
            await browser.close();
        }
    } finally {
        server.close();
        await fs.rm(root, { recursive: true, force: true });
    }
}

checkStdlibSearch(process.argv[2], process.argv[3], process.argv.slice(4)).catch((error) => {
    console.error(error);
    process.exitCode = 1;
});
