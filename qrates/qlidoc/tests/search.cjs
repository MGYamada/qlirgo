// Run with Playwright installed and the qlidoc and Chromium executable paths.
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const { once } = require('node:events');
const fs = require('node:fs/promises');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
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

async function checkStdlibSearch(qlidoc, executablePath, args) {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'qlidoc-search-'));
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
