// Run against a packaged server, its adjacent public/ directory, and the matching CLI.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { appendFile, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, isAbsolute, join } from "node:path";
import test from "node:test";
import { setTimeout as sleep } from "node:timers/promises";

const chrome = process.env.SCHRONU_TEST_CHROME;
const serverBinary = process.env.SCHRONU_TEST_WEB_SERVER;
const cliBinary = process.env.SCHRONU_TEST_CLI;
const taskId = "c9a7aa9a-62d2-40f0-a97d-13c91e9f0321";
const taskName = "保存契約用タスク " + "LongOfflineTaskName".repeat(5);
const minute = 60_000;
const hour = 60 * minute;

async function until(description, attempt, timeout = 30_000) {
    const deadline = Date.now() + timeout;
    do {
        const value = await attempt();
        if (value) return value;
        await sleep(100);
    } while (Date.now() < deadline);
    throw Error("Timed out waiting for " + description);
}

async function isolatedServer(work, actualSeconds = 0, estimatedSeconds = 3600, name = taskName, { startOfDayTime = "06:00", endOfDayOffsetMinutes = 360 } = {}) {
    const storage = join(work, "tasks");
    const project = join(storage, "fixture");
    const yaml = join(project, "project.yaml");
    const config = join(work, "config.yaml");
    await mkdir(project, { recursive: true });
    await writeFile(yaml, `project:
  name: ${name}
  id: ${taskId}
  estimated_work_seconds: ${estimatedSeconds}
  actual_work_seconds: ${actualSeconds}
  create_time: "2025/01/01 07:00:00"
  start_time: "2025/01/01 07:00:00"
`);
    await writeFile(config, `busy_time_slots_yaml_path: slots.yaml\nstart_of_day_time: "${startOfDayTime}"\nend_of_day_offset_minutes: ${endOfDayOffsetMinutes}\n`);
    const days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    await writeFile(join(work, "slots.yaml"), "days_of_week:\n" +
        days.map(day => `  - day_of_week: ${day}\n    busy_time_slots: []\n`).join(""));

    const listener = createServer().listen(0, "127.0.0.1");
    await once(listener, "listening");
    const port = listener.address().port;
    await new Promise(resolve => listener.close(resolve));
    const url = "http://127.0.0.1:" + port;
    const env = {
        ...process.env, TZ: "Asia/Tokyo", SCHRONU_STORAGE_DIR: storage,
        SCHRONU_CONFIG_PATH: config, DIOXUS_PUBLIC_PATH: join(dirname(serverBinary), "public"),
        PORT: String(port),
    };
    let child;
    return {
        url,
        yaml: () => readFile(yaml, "utf8"),
        cli: (...args) => execFileSync(cliBinary, args, { cwd: work, env, encoding: "utf8" }),
        async start() {
            child = spawn(serverBinary, [], { cwd: work, env, stdio: ["ignore", "ignore", "pipe"] });
            let log = "";
            child.stderr.on("data", bytes => { log = (log + bytes).slice(-2000); });
            await once(child, "spawn");
            await until("isolated server", () => {
                if (child.exitCode !== null) throw Error("Server exited: " + log);
                return fetch(url).then(response => response.ok, () => false);
            });
        },
        async stop() {
            if (child?.pid && child.exitCode === null && !child.signalCode) {
                const exited = once(child, "exit");
                child.kill();
                await exited;
            }
        },
    };
}

// Each call starts a completely new browser process against the same test-owned profile.
async function withBrowser(profile, url, timezoneId, visit, {
    offlineAtStartup = false, navigatorOverrides, viewportWidth = 412,
} = {}) {
    const portFile = join(profile, "DevToolsActivePort");
    await rm(portFile, { force: true });
    const browser = spawn(chrome, [
        // Keep the emulated layout width independent of the host's scrollbar gutter.
        "--hide-scrollbars",
        "--headless", "--disable-gpu", "--disable-background-networking", "--disable-sync",
        "--no-first-run", "--no-default-browser-check", "--remote-debugging-address=127.0.0.1",
        "--remote-debugging-port=0", "--user-data-dir=" + profile, "about:blank",
    ], { stdio: "ignore" });
    let socket;
    try {
        await once(browser, "spawn");
        const debuggerUrl = await until("Chromium's test tab", async () => {
            if (browser.exitCode !== null) throw Error("Chromium exited: " + browser.exitCode);
            const port = await readFile(portFile, "utf8").then(text => text.split("\n")[0], () => "");
            if (!port) return;
            const pages = await fetch(`http://127.0.0.1:${port}/json/list`).then(r => r.json(), () => []);
            return pages.find(page => page.type === "page")?.webSocketDebuggerUrl;
        });
        socket = new WebSocket(debuggerUrl);
        await once(socket, "open");
        let nextId = 0;
        const replies = new Map();
        const requestUrls = [];
        const openedWindows = [];
        let onPaused;
        socket.addEventListener("message", ({ data }) => {
            const packet = JSON.parse(data);
            if (packet.method === "Fetch.requestPaused") onPaused?.(packet.params);
            if (packet.method === "Network.requestWillBeSent") requestUrls.push(packet.params.request.url);
            if (packet.method === "Page.windowOpen") openedWindows.push(packet.params);
            const reply = replies.get(packet.id);
            if (reply) {
                replies.delete(packet.id);
                if (packet.error) reply.reject(Error(packet.error.message));
                else reply.resolve(packet.result);
            }
        });
        socket.addEventListener("close", () => {
            for (const reply of replies.values()) reply.reject(Error("Chromium disconnected"));
            replies.clear();
        });
        function command(method, params = {}) {
            const id = ++nextId;
            const reply = Promise.withResolvers();
            replies.set(id, reply);
            socket.send(JSON.stringify({ id, method, params }));
            return reply.promise;
        }
        async function evaluate(expression, userGesture = false) {
            const { result, exceptionDetails } = await command("Runtime.evaluate", {
                expression, returnByValue: true, userGesture, awaitPromise: true,
            });
            if (exceptionDetails) throw Error(exceptionDetails.exception?.description || exceptionDetails.text);
            return result.value;
        }
        const page = {
            evaluate,
            openedWindows,
            async tabCount() {
                const { targetInfos } = await command("Target.getTargets");
                return targetInfos.filter(target => target.type === "page").length;
            },
            requestCount: path => requestUrls.filter(url => new URL(url).pathname === path).length,
            apiRequestCount: () => requestUrls.filter(url => new URL(url).pathname.startsWith("/api/")).length,
            setOffline: offline => command("Network.overrideNetworkState", {
                offline, latency: 0, downloadThroughput: -1, uploadThroughput: -1,
            }),
            async tap(x, y) {
                await command("Emulation.setTouchEmulationEnabled", { enabled: true });
                await command("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
                await command("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
            },
            async arrowRight() {
                const key = { key:"ArrowRight", code:"ArrowRight", windowsVirtualKeyCode:39 };
                await command("Input.dispatchKeyEvent", {type:"keyDown", ...key});
                await command("Input.dispatchKeyEvent", {type:"keyUp", ...key});
            },
            async openOfflineSettings() {
                await this.click("一覧");
                const open = await evaluate("document.querySelector('.offline-shell .display-timezone-settings')?.open");
                if (!open) await this.click("設定");
                await this.show("オフライン利用");
            },
            async showPending(count) {
                const fromSession = await evaluate("document.querySelector('.tabs .is-selected')?.textContent === 'セッション'");
                await this.openOfflineSettings();
                await this.show("未送信" + count + "件");
                await this.click("設定");
                if (fromSession) await this.click("セッション");
            },
            async waitForSyncDisabled(disabled) {
                await this.openOfflineSettings();
                await until("sync disabled = " + disabled, () =>
                    evaluate(`document.querySelector('.offline-sync')?.disabled === ${disabled}`), 3000);
            },
            async sync() {
                await this.openOfflineSettings();
                await this.click("同期");
            },
            setViewport: (width, height = 760) => command("Emulation.setDeviceMetricsOverride", {
                width, height, deviceScaleFactor: 1, mobile: width < 768,
            }),
            show: label => until(label, async () => (await evaluate("document.body?.innerText || ''")).includes(label)),
            clock: epoch => evaluate(`Date.now = () => ${epoch}; true`),
            click(label) {
                return until("enabled " + label, () => evaluate(`(() => {
                    const label = ${JSON.stringify(label)};
                    const button = [...document.querySelectorAll("button,summary")].find(element =>
                        !element.disabled && element.getClientRects().length &&
                        (element.textContent.trim() === label || element.getAttribute("aria-label") === label || element.title === label));
                    if (button) button.click();
                    return Boolean(button);
                })()`));
            },
            async whileResponseHeld(path, start, check) {
                let reply;
                onPaused = event => { reply = event; };
                await command("Fetch.enable", { patterns: [{ urlPattern: "*" + path, requestStage: "Response" }] });
                try {
                    await start();
                    const { requestId } = await until("held reply for " + path, () => reply);
                    await check();
                    await command("Fetch.continueRequest", { requestId });
                } finally {
                    onPaused = undefined;
                    await command("Fetch.disable");
                }
            },
            async dropSyncReply() {
                const interrupted = Promise.withResolvers();
                onPaused = async ({ requestId, responseStatusCode }) => {
                    try {
                        assert.equal(responseStatusCode, 200);
                        await until("sync is busy", () => evaluate(`(() => {
                            const button = document.querySelector(".offline-sync");
                            return button?.disabled && button.textContent === "処理中…";
                        })()`), 3000);
                        await command("Fetch.failRequest", { requestId, errorReason: "ConnectionReset" });
                        interrupted.resolve();
                    } catch (error) { interrupted.reject(error); }
                };
                await command("Fetch.enable", { patterns: [{
                    urlPattern: "*/api/web_sync_offline_operation*", requestStage: "Response",
                }] });
                try {
                    await page.sync();
                    await Promise.race([interrupted.promise, sleep(15_000, null, { ref: false })
                        .then(() => { throw Error("No sync response to drop"); })]);
                } finally {
                    await command("Fetch.disable");
                }
            },
        };
        await command("Page.enable");
        await command("Network.enable");
        await command("Emulation.setTimezoneOverride", { timezoneId });
        await page.setViewport(viewportWidth);
        if (navigatorOverrides) {
            await command("Page.addScriptToEvaluateOnNewDocument", {
                source: `for (const [key, value] of Object.entries(${JSON.stringify(navigatorOverrides)})) {
                    Object.defineProperty(navigator, key, { value });
                }`,
            });
        }
        if (offlineAtStartup) await page.setOffline(true);
        await command("Page.navigate", { url });
        await visit(page);
    } finally {
        if (browser.pid && browser.exitCode === null && !browser.signalCode) {
            const exited = once(browser, "exit");
            if (socket?.readyState === WebSocket.OPEN) {
                socket.send(JSON.stringify({ id: -1, method: "Browser.close" }));
            } else {
                browser.kill();
            }
            const killIfStuck = setTimeout(() => browser.kill("SIGKILL"), 5000);
            try { await exited; } finally { clearTimeout(killIfStuck); }
        }
        socket?.close();
    }
}

function jst(epoch) {
    return new Date(epoch + 9 * hour).toISOString().slice(0, 19).replaceAll("-", "/").replace("T", " ");
}

async function scheduleLayout(page, width) {
    await page.setViewport(width);
    const layout = await page.evaluate(`(() => {
        const table = document.querySelector(".task-list-view .task-table");
        const row = table.querySelector(".session-start").closest("tr");
        const columns = cells => Array.from(cells, cell => {
            const rect = cell.getBoundingClientRect();
            return [rect.left, rect.width];
        });
        const name = row.querySelector(".task-name-scroll");
        return {
            width: document.documentElement.scrollWidth,
            headings: columns(table.tHead.rows[0].cells),
            columns: columns(row.cells),
            rowHeight: row.offsetHeight,
            nameScrolls: name.scrollWidth > name.clientWidth,
        };
    })()`);
    assert.equal(layout.width, width);
    assert.equal(layout.columns.length, 4);
    assert.deepEqual(layout.columns, layout.headings);
    if (width === 320) assert(layout.nameScrolls);
    return layout;
}

async function prepareOffline(page) {
    await page.click("オフラインで使う");
    // The debug WASM bundle is hashed before the offline shell can mount.
    await until("offline preparation", () => page.evaluate("!!document.querySelector('.offline-shell')"), 90_000);
}

async function savedSchedule(page) {
    await until("saved date buttons", () => page.evaluate("Boolean(document.querySelector('.offline-shell .date-pill[title]:not(:disabled)'))"));
    assert.doesNotMatch(await page.evaluate("document.body.innerText"), /準備完了|準備が完了しました/);
}

async function expectTodaySchedule(page) {
    await until("today's offline scheduled list after the last session ends", () => page.evaluate(`(() => {
        const today = new Date(Date.now() + (9 - 6) * 60 * 60 * 1000).toISOString().slice(0, 10);
        return Boolean(document.querySelector('.offline-shell .task-table:not(.all-task-table)')) &&
            document.querySelector('.list-mode-control [aria-selected=true]')?.textContent.trim() === '予定' &&
            document.querySelector('.date-pill[aria-pressed=true]')?.title === today &&
            document.querySelector('.date-jump-input')?.value === '';
    })()`));
}

async function lockFromList(page) {
    await page.click("セッション");
    await page.click("持ち歩きロック");
    await page.show("操作ロック中");
    await page.click("一覧");
}

async function startWhileLocked(page, name, expectedSessions = 1) {
    await page.click(name + ": セッションに追加");
    await page.show("操作ロック中");
    await page.show("記録して完了");
    assert.equal(await page.evaluate("document.querySelectorAll('.session-card').length"), expectedSessions);
    assert.equal(await page.evaluate("document.querySelectorAll('.session-actions button:enabled').length"), 0);
}

async function selectSavedDate(page, date) {
    await page.click(date);
    await until("selected " + date, () => page.evaluate(
        `document.querySelector('.offline-shell .date-pill[aria-pressed=true]')?.title === ${JSON.stringify(date)}`
    ));
}

async function selectSavedTaskDate(page) {
    const dates = await page.evaluate("Array.from(document.querySelectorAll('.offline-shell .date-pill[title]:not(:disabled)'), b => b.title)");
    assert.equal(dates.length, 7);
    for (const date of dates) {
        await selectSavedDate(page, date);
        if (await page.evaluate("Boolean(document.querySelector('.session-start'))")) return date;
    }
    assert.fail("Fixture task must appear in the saved week");
}

async function assertCompletedTaskHidden(page, date) {
    await selectSavedDate(page, date);
    assert.equal(await page.evaluate("document.querySelectorAll('.task-row').length"), 0);
    assert.equal(await page.evaluate("document.querySelector('.task-heading').getAttribute('aria-label')"), "タスク 0件");
    await page.evaluate(`{
        const input = document.querySelector('.task-name-filter-input');
        input.value = ${JSON.stringify(taskName)};
        input.dispatchEvent(new Event('input', { bubbles: true }));
    }`);
    await page.show("一致するタスクがありません");
    await page.click("全て");
    await until("offline all excludes locally completed task", () => page.evaluate(`Boolean(
        document.querySelector('.all-task-table .task-heading[aria-label="タスク 0件"]'))`));
    await page.click("検索文字列をクリア");
    await selectSavedDate(page, date);
}

async function assertCompletedRows(page, epoch, expected, offline = true, expectedRatio, startOfDayMinutes = 360) {
    const date = jst(epoch - startOfDayMinutes * minute).slice(0, 10);
    if (!offline) {
        await until("online list ready", () => page.evaluate(`!document.querySelector('.offline-shell, main[inert]') &&
            Boolean(document.querySelector('.list-screen .date-pill[title]:not(:disabled)'))`));
    }
    await page.click("完了");
    await until("completion controls", () => page.evaluate("Boolean(document.querySelector('.completed-list-view .date-jump-input')) && !document.querySelector('main[inert]')"));
    await page.evaluate(`{
        const field = document.querySelector('.date-jump-input');
        field.value = ${JSON.stringify(date)};
        field.dispatchEvent(new Event('input', { bubbles: true }));
    }`);
    await page.click("入力した日付を表示");
    await until("completed rows on " + date, async () => {
        const rows = await page.evaluate(`Array.from(document.querySelectorAll('.completed-task-table tbody tr'),
            row => [row.querySelector('strong').textContent.trim(), row.querySelector('.completed-actual').textContent])`);
        const count = await page.evaluate("document.querySelector('.completed-report-count')?.textContent");
        return count === expected.length + "件" && JSON.stringify(rows) === JSON.stringify(expected);
    });
    if (offline) {
        await page.show("オフラインで完了した実績合計");
        assert.deepEqual(await page.evaluate("Array.from(document.querySelectorAll('.completed-project'), e => e.textContent)"), expected.map(() => taskName));
        if (expected.length > 1) {
            await page.click("完了時刻を古い順にする");
            await until("oldest first", () => page.evaluate("Boolean(document.querySelector('.completed-time[aria-sort=ascending]'))"));
            assert.deepEqual(await page.evaluate("Array.from(document.querySelectorAll('td.completed-actual'), e => e.textContent)"),
                expected.map(([, time]) => time).reverse());
            await page.click("完了時刻を新しい順にする");
        }
        const summary = await page.evaluate("document.querySelector('.completed-report-summary dd').textContent");
        const ratio = () => page.evaluate("document.querySelector('.completed-report-summary-item:last-child dd').textContent");
        if (expectedRatio !== undefined) assert.equal(await ratio(), expectedRatio);
        const seconds = expected.reduce((sum, [, time]) => sum + time.split(":").reduce((n, part) => 60 * n + Number(part), 0), 0);
        assert.equal(summary, new Date(seconds * 1000).toISOString().slice(11, 19));
        await page.evaluate(`{
            const field = document.querySelector('.task-name-filter-input');
            field.value = 'unmatched-filter';
            field.dispatchEvent(new Event('input', { bubbles: true }));
        }`);
        await page.show("一致するタスクがありません");
        assert.equal(await page.evaluate("document.querySelector('.completed-report-count').textContent"), "0件");
        assert.equal(await page.evaluate("document.querySelector('.completed-report-summary dd').textContent"), summary);
        if (expectedRatio !== undefined) assert.equal(await ratio(), expectedRatio);
        await page.click("検索文字列をクリア");
    }
    await page.click("予定");
    await until("scheduled view for the same date", () => page.evaluate(
        "Boolean(document.querySelector('.task-heading')) || document.body.innerText.includes('この日のデータは保存されていません')"));
}

async function sessionLayout(page, width) {
    await page.setViewport(width);
    const layout = await page.evaluate(`(() => {
        const card = document.querySelector(".session-card");
        const rect = selector => card.querySelector(selector)?.getBoundingClientRect();
        const heading = rect(".session-card-heading");
        const timing = rect(".session-timing");
        const progress = rect("[role=progressbar]");
        const actions = rect(".session-actions");
        if (!heading || !timing || !progress || !actions) return null;
        const buttons = [...card.querySelectorAll(".session-actions button")];
        return {
            width: document.documentElement.scrollWidth,
            columns: [heading, timing, progress, actions].map(box => [box.left, box.width]),
            cardTop: card.getBoundingClientRect().top,
            nav: Array.from(document.querySelectorAll(".tabs"), nav => {
                const { top, height } = nav.getBoundingClientRect();
                return [top, height];
            }),
            stacked: heading.bottom <= timing.top && timing.bottom <= progress.top && progress.bottom <= actions.top,
            sideBySide: heading.right <= progress.left && timing.right <= progress.left && progress.right <= actions.left,
            buttons: buttons.map(button => {
                const box = button.getBoundingClientRect();
                return [button.textContent.trim(), box.left - actions.left, box.top - actions.top, box.width];
            }),
        };
    })()`);
    assert(layout, "Session card has a heading, timer, progress bar and actions");
    assert.equal(layout.width, width);
    assert(width <= 832 ? layout.stacked : layout.sideBySide);
    assert.equal(layout.buttons.length, 6);
    return layout;
}

test("offline session opens a saved URL while locked after a cold restart", {
    skip: !(chrome && serverBinary), timeout: 120_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-offline-link-"));
    const profile = join(work, "profile");
    const link = "http://127.0.0.1:65535/offline-task-link";
    let server;
    try {
        server = await isolatedServer(work, 0, 1800, `${taskName} ${link}`);
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await page.click("設定");
            await prepareOffline(page);
        });
        await server.stop();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            await selectSavedTaskDate(page);
            await lockFromList(page);
            await startWhileLocked(page, taskName);
            assert.equal(page.apiRequestCount(), 0);
        }, { offlineAtStartup: true });
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.show("操作ロック中");
            const selector = ".offline-shell button.session-task-link:not(:disabled)";
            await until("saved session link", () => page.evaluate(`Boolean(document.querySelector(${JSON.stringify(selector)}))`));
            const calls = page.apiRequestCount();
            const tabs = await page.tabCount();
            await page.evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`, true);
            const opened = await until("the saved URL is opened", () => page.openedWindows[0]);
            assert.equal(opened.url, link);
            await until("a new browser tab", async () => (await page.tabCount()) === tabs + 1);

            await page.evaluate("window.open = () => null; true");
            await page.click(taskName + ": 開");
            await page.show("新しいタブを開けませんでした。ポップアップの設定を確認してください。");
            await page.show("操作ロック中");
            await page.showPending(0);
            assert.equal(page.apiRequestCount(), calls);
        }, { offlineAtStartup: true });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

test("offline Obsidian shortcut survives restart on Mac and stays hidden on iPad", {
    skip: !(chrome && serverBinary), timeout: 120_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-offline-obsidian-"));
    const profile = join(work, "profile");
    let server;
    try {
        server = await isolatedServer(work);
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await page.click("設定");
            await prepareOffline(page);
        });
        await server.stop();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            await selectSavedTaskDate(page);
            await page.click(taskName + ": セッションに追加");
            await page.show("記録して完了");
            await page.click("持ち歩きロック");
            await page.show("操作ロック中");
            await until("saved Obsidian shortcut while locked", () => page.evaluate(
                "Boolean(document.querySelector('.session-obsidian-shortcut:not(:disabled)'))"
            ));
            assert.equal(page.apiRequestCount(), 0);
        }, { offlineAtStartup: true, navigatorOverrides: { platform: "MacIntel", maxTouchPoints: 0 } });
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.show("操作ロック中");
            assert.equal(await page.evaluate("document.querySelector('.session-obsidian-shortcut')"), null);
            assert.equal(page.apiRequestCount(), 0);
        }, { offlineAtStartup: true, navigatorOverrides: { platform: "MacIntel", maxTouchPoints: 5 } });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

test("offline early completion releases the remaining work in the sleep panel", {
    skip: !(chrome && serverBinary), timeout: 120_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-offline-sleep-"));
    const profile = join(work, "profile");
    let server;
    try {
        server = await isolatedServer(work, 0, 1800);
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await page.click("設定");
            await prepareOffline(page);
            await savedSchedule(page);
        });
        await server.stop();
        const start = Math.floor(Date.now() / 1000) * 1000;
        const finish = start + 10 * minute;
        const sleepSeconds = page => page.evaluate(`(() => {
            const text = document.querySelector("#schronu-buffer-ready .buffer-value")?.textContent;
            if (!text) return null;
            const seconds = text.replace(/^-/, "").split(":").reduce((sum, unit) => sum * 60 + Number(unit), 0);
            return text.startsWith("-") ? -seconds : seconds;
        })()`);
        let expected;
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            await selectSavedTaskDate(page);
            await page.clock(start);
            await page.click(taskName + ": セッションに追加");
            await page.show("記録して完了");
            await page.clock(finish);
            await page.show("経過 00:10:00");
            const before = await sleepSeconds(page);
            assert(Number.isFinite(before));
            expected = before + 20 * 60;
            await page.click("記録して完了");
            await page.showPending(1);
            await page.click("セッション");
            assert.equal(await sleepSeconds(page), expected);
        }, { offlineAtStartup: true });
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.clock(finish);
            await page.click("セッション");
            await page.show("睡眠時間");
            await until("restored sleep duration", async () => (await sleepSeconds(page)) === expected);
        }, { offlineAtStartup: true });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

for (const completion of ["記録して完了", "計測を破棄して完了"]) {
    test("offline parent handoff, restart and sync: " + completion, {
        skip: !(chrome && serverBinary && cliBinary), timeout: 120_000,
    }, async () => {
        const work = await mkdtemp(join(tmpdir(), "schronu-parent-handoff-"));
        const profile = join(work, "profile");
        const childName = "引き継ぎ対象の子";
        const start = Math.floor((Date.now() - hour) / 1000) * 1000;
        const finished = start + minute;
        let server;
        try {
            server = await isolatedServer(work, 30);
            await appendFile(join(work, "tasks/fixture/project.yaml"), `  children:
    - name: ${childName}
      id: ab862adf-d779-430c-9119-157af60c7815
      estimated_work_seconds: 300
      actual_work_seconds: 10
      create_time: "2025/01/01 07:00:00"
      start_time: "2025/01/01 07:00:00"
`);
            await server.start();
            await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
                await page.click("一覧");
                await page.click("設定");
                await prepareOffline(page);
                await savedSchedule(page);
            });
            await server.stop();
            await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
                await savedSchedule(page);
                await selectSavedTaskDate(page);
                await page.clock(start);
                await page.click(childName + ": セッションに追加");
                await page.clock(finished);
                const complete = async () => {
                    await page.click(completion);
                    if (completion === "計測を破棄して完了") {
                        await page.click(childName + ": 計測を破棄して完了を確定");
                    }
                };
                await page.evaluate(`{
                    const put = IDBObjectStore.prototype.put;
                    IDBObjectStore.prototype.put = function(value, key) {
                        if (key === 'active' && this.name === 'offline') {
                            IDBObjectStore.prototype.put = put;
                            throw Error('handoff write interrupted');
                        }
                        return put.call(this, value, key);
                    };
                }`);
                await complete();
                await page.show("handoff write interrupted");
                await page.showPending(0);
                assert.match(await page.evaluate("document.querySelector('.session-card-heading').textContent"), new RegExp(childName));
                await page.click("一覧");
                await assertCompletedRows(page, finished, []);
                await page.click("セッション");
                await complete();
                await until("last child starts parent", () => page.evaluate(
                    `document.querySelector('.session-card-heading')?.textContent.includes(${JSON.stringify(taskName)})`
                ), 4000);
                await page.showPending(1);
            }, { offlineAtStartup: true });
            await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
                await page.clock(finished + minute);
                await page.show(taskName);
                await page.show("経過 00:01:00");
                await page.click("計測を破棄して解除");
                await savedSchedule(page);
                await selectSavedTaskDate(page);
                await page.click(taskName + ": セッションに追加");
                await page.show("記録して完了");
                await page.clock(finished + 3 * minute);
                await page.click("記録して完了");
                await savedSchedule(page);
                await page.click("セッション");
                await page.showPending(2);
                await server.start();
                await page.setOffline(false);
                await page.sync();
                await page.show("同期しました");
            }, { offlineAtStartup: true });
            const persisted = await server.yaml();
            assert.equal((persisted.match(/status: done/g) || []).length, 2);
            assert.match(persisted, /actual_work_seconds: 150\b/);
            assert.match(persisted, completion === "記録して完了" ? /actual_work_seconds: 70\b/ : /actual_work_seconds: 10\b/);
        } finally {
            try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
        }
    });
}

test("offline schedule, cold timer restoration and replay of a committed split", {
    skip: !(chrome && serverBinary && cliBinary), timeout: 120_000,
}, async () => {
    assert([chrome, serverBinary, cliBinary].every(isAbsolute), "Pass absolute executable paths");
    const work = await mkdtemp(join(tmpdir(), "schronu-offline-product-"));
    const profile = join(work, "profile");
    let server;
    try {
        server = await isolatedServer(work);
        await server.start();
        // Anchor all simulated button-clicks in the past relative to the real server.
        const start = Math.floor((Date.now() - 6 * hour) / 1000) * 1000;
        const split = start + 25 * minute;
        const resumed = split + 5 * minute;
        const finished = resumed + 5 * hour;
        const splitName = taskName + "-" + jst(split).slice(0, 16).replaceAll("/", "").replace(" ", "-").replace(":", "");
        const sameDay = jst(split - 6 * hour).slice(0, 10) === jst(finished - 6 * hour).slice(0, 10);
        const finalRows = [[taskName, "05:00:00"]];
        if (sameDay) finalRows.push([splitName, "00:25:00"]);
        let selectedDate;
        const onlineLayouts = new Map();
        const sessionLayouts = new Map();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await until("online dates ready", () => page.evaluate("Boolean(document.querySelector('.date-pill:nth-child(2):not(:disabled)'))"));
            const days = await page.evaluate("Array.from(document.querySelectorAll('.date-pill'), b => b.textContent.trim()).slice(1, 8)");
            for (const day of days) {
                await page.click(day);
                await until("selected online day", () => page.evaluate(`!document.querySelector('main[inert]') && document.querySelector('.date-pill[aria-pressed=true]')?.textContent.trim() === ${JSON.stringify(day)}`));
                if (await page.evaluate("Boolean(document.querySelector('.task-list-view .session-start'))")) break;
            }
            for (const width of [320, 412, 1024]) onlineLayouts.set(width, await scheduleLayout(page, width));
            await lockFromList(page);
            await startWhileLocked(page, taskName);
            await page.click("通常モードへ戻す");
            await page.click("確認して解除");
            for (const width of [320, 412, 834, 1024]) sessionLayouts.set(width, await sessionLayout(page, width));
            await page.click("計測を破棄して解除");
            await page.setViewport(412);
            await page.click("設定");
            await prepareOffline(page);
            await savedSchedule(page);
            const toolbarTop = await page.evaluate("document.querySelector('.task-table').getBoundingClientRect().top");
            await page.openOfflineSettings();
            await page.show("未送信0件");
            await page.show("保存時点");
            assert.equal(await page.evaluate("document.querySelector('.task-table').getBoundingClientRect().top"), toolbarTop);
            await page.click("設定");
            await page.click("完了");
            await page.whileResponseHeld("/api/web_prepare_offline", () => page.sync(), async () => {
                await page.click("予定");
                await page.click("全て");
                await until("session start disabled during sync", () => page.evaluate(
                    "document.querySelector('.all-task-table .session-start')?.disabled"));
                await page.click("完了");
            });
            await page.show("同期しました");
            await until("online background", () => page.evaluate("getComputedStyle(document.body).backgroundColor === 'rgb(245, 248, 246)'"));
            await page.click("一覧");
            await page.click("設定");
            await prepareOffline(page);
            await savedSchedule(page);
            const calls = page.apiRequestCount();
            await page.click("負荷");
            await expectLoadTab(page, "ρ推移");
            await page.click("日別負荷");
            await page.show("から14日の負荷");
            assert.equal(await page.evaluate("getComputedStyle(document.body).backgroundColor"), "rgb(240, 235, 247)");
            assert.equal(await page.evaluate("document.querySelector('.offline-sync')"), null);
            assert.equal(await page.evaluate("document.querySelectorAll('.load-day').length"), 14);
            assert.equal(await page.evaluate("document.querySelectorAll('.load-day:disabled').length"), 0);
            await page.evaluate("document.querySelectorAll('.load-day')[6].click()");
            const lastSavedDate = await until("scheduled dates after load date selection", () => page.evaluate(
                "[...document.querySelectorAll('.task-list-view .date-pill[title]')].at(-1)?.title"));
            assert.equal(await page.evaluate("document.querySelector('.date-pill[title][aria-pressed=true]')?.title"), lastSavedDate);
            assert.equal(await page.evaluate("document.querySelector('.date-jump-input').value"), "");
            const nextDay = new Date(lastSavedDate + "T00:00:00Z");
            nextDay.setUTCDate(nextDay.getUTCDate() + 1);
            const firstUnsavedDate = nextDay.toISOString().slice(0, 10);
            await page.click("負荷");
            await page.click("日別負荷");
            await page.show("から14日の負荷");
            await page.evaluate("document.querySelectorAll('.load-day')[7].click()");
            await page.show(firstUnsavedDate + " この日のデータは保存されていません");
            assert.equal(await page.evaluate("document.querySelector('.date-jump-input').value"),
                firstUnsavedDate.split("-").map(Number).join("/"));
            assert.equal(await page.evaluate("document.querySelector('.date-pill[title][aria-pressed=true]')"), null);
            assert.equal(page.apiRequestCount(), calls);
            await page.click("負荷");
            await page.click("繰返負荷");
            await page.show("から28日の負荷");
        });
        await server.stop();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await expectLoadTab(page, "ρ推移");
            await page.click("一覧");
            await savedSchedule(page);
            selectedDate = await selectSavedTaskDate(page);
            assert.equal(await page.evaluate("getComputedStyle(document.body).backgroundColor"), "rgb(240, 235, 247)");
            for (const [width, layout] of onlineLayouts) assert.deepEqual(await scheduleLayout(page, width), layout);
            assert(await page.evaluate("Boolean(document.querySelector('.task-defer:disabled'))"));
            await page.evaluate("document.querySelector('.deviation-sort input').click()");
            await until("offline deviation sort", () => page.evaluate("Boolean(document.querySelector('.deviation-heading[aria-sort=descending]'))"));
            await page.evaluate(`const input = document.querySelector('.task-name-filter-input');
                input.value = 'unmatched-filter'; input.dispatchEvent(new Event('input', { bubbles: true }));`);
            await page.show("一致するタスクがありません");
            await page.click("検索文字列をクリア");
            await page.setViewport(320);
            await page.clock(start);
            await page.click(taskName + ": セッションに追加");
            await page.show("記録して分割");
            assert.equal(await page.evaluate("getComputedStyle(document.body).backgroundColor"), "rgb(240, 235, 247)");
            for (const [width, layout] of sessionLayouts) assert.deepEqual(await sessionLayout(page, width), layout);
            assert.equal(await page.evaluate("document.querySelector('.session-action-complete-without-recording').disabled"), false);
            await page.clock(split);
            await page.click("記録して分割");
            await savedSchedule(page);
            await assertCompletedRows(page, split, [[splitName, "00:25:00"]]);
            await page.click("セッション");
            await page.showPending(1);
            assert(await page.evaluate("document.querySelector('.session-empty input')?.disabled && document.querySelector('.session-empty button')?.disabled"));
        });
        await withBrowser(profile, server.url, "America/Los_Angeles", async page => {
            await page.click("セッション");
            await page.showPending(1);
            await page.click("一覧");
            await page.click(selectedDate);
            await page.show("ロサンゼルス");
            await page.clock(resumed);
            await page.click(taskName + ": セッションに追加");
            await page.show("記録して完了");
            await until("restored remaining time", () => page.evaluate("document.querySelector('.session-remaining')?.textContent === '35:00'"));
        });
        await withBrowser(profile, server.url, "Asia/Taipei", async page => {
            await page.show("記録して完了");
            await page.clock(finished);
            await page.show("経過 05:00:00");
            await sessionLayout(page, 320);
            assert(await page.evaluate("document.querySelector('.session-remaining.is-overrun') !== null"));
            await page.click("記録して完了");
            await savedSchedule(page);
            await assertCompletedTaskHidden(page, selectedDate);
            await assertCompletedRows(page, finished, finalRows);
        }, { offlineAtStartup: true });
        await withBrowser(profile, server.url, "Asia/Taipei", async page => {
            await savedSchedule(page);
            await assertCompletedTaskHidden(page, selectedDate);
            await assertCompletedRows(page, finished, finalRows);
            await page.click("セッション");
            await page.showPending(2);
            assert.doesNotMatch(await server.yaml(), /status: done/);
            await page.click("持ち歩きロック");
            await page.waitForSyncDisabled(true);
            await page.click("セッション");
            await page.click("通常モードへ戻す");
            await page.click("確認して解除");
            await page.waitForSyncDisabled(false);
            await page.sync();
            await page.show("サーバーに接続できません");
            await page.showPending(2);
            await server.start();
            await page.setOffline(false);
            await page.dropSyncReply();
            await page.show("サーバーに接続できません");
            await page.showPending(2);
            assert.match(await server.yaml(), /actual_work_seconds: 1500\b/);
            await page.sync();
            await page.show("同期しました");
            assert.equal(await page.evaluate("getComputedStyle(document.querySelector('.offline-notice')).position"), "fixed");
            await page.click("一覧");
            await assertCompletedRows(page, finished, finalRows, false);
            if (!sameDay) await assertCompletedRows(page, split, [[splitName, "00:25:00"]], false);
            await until("sync notice dismissed", () => page.evaluate("!document.body.innerText.includes('同期しました')"), 6000);
        }, { offlineAtStartup: true });
        const persisted = await server.yaml();
        assert.equal((persisted.match(/status: done/g) || []).length, 2);
        assert.match(persisted, /actual_work_seconds: 1500\b/);
        assert.match(persisted, /actual_work_seconds: 18000\b/);
        assert(persisted.includes(jst(split)) && persisted.includes(jst(finished)));
        assert.match(server.cli("検証"), /検証: OK/);
        const dates = new Set([split, finished].map(epoch => jst(epoch - 6 * hour).slice(0, 10)));
        const reports = [...dates].map(date => server.cli("済", date)).join("\n");
        assert(reports.includes(taskId) && reports.includes("00:25:00") && reports.includes("05:00:00"));
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

test("discarded measurement persists through offline restart and sync replay", {
    skip: !(chrome && serverBinary && cliBinary), timeout: 120_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-discard-completion-"));
    const profile = join(work, "profile");
    let server;
    try {
        server = await isolatedServer(work, 1800);
        const start = Math.floor((Date.now() - hour) / 1000) * 1000;
        const confirmed = start + 20 * minute;
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await page.click("設定");
            await prepareOffline(page);
            await savedSchedule(page);
        });
        await server.stop();
        let selectedDate;
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            selectedDate = await selectSavedTaskDate(page);
            await page.clock(start);
            await page.evaluate("Object.defineProperty(navigator, 'platform', { value: 'MacIntel', configurable: true })");
            await page.click(taskName + ": セッションに追加");
            await page.show("開始時実績 30:00");
            assert.equal(await page.evaluate("document.querySelector('.session-timer-shortcut')?.disabled"), false);
            await page.click("持ち歩きロック");
            assert.equal(await page.evaluate("document.querySelector('.session-timer-shortcut').disabled"), true);
            assert.equal(await page.evaluate("document.querySelector('.session-action-complete-without-recording').disabled"), true);
            await page.click("通常モードへ戻す");
            await page.click("確認して解除");
            assert.equal(await page.evaluate("document.querySelector('.session-action-complete-without-recording').disabled"), false);
            await page.clock(start + 10 * minute);
            await page.click("計測を破棄して完了");
            await page.click("キャンセル");
            await page.showPending(0);
            await page.click("一覧");
            await assertCompletedRows(page, confirmed, [], true, "--");
            await selectSavedDate(page, selectedDate);
            await page.show(taskName);
            assert.equal(await page.evaluate("document.querySelector('.task-heading').getAttribute('aria-label')"), "タスク 1件");
            await page.click("セッション");
            await page.clock(confirmed - minute);
            await page.show("経過 00:19:00");
            await page.click("計測を破棄して完了");
            await page.clock(confirmed);
            await page.click(taskName + ": 計測を破棄して完了を確定");
            await savedSchedule(page);
            await assertCompletedTaskHidden(page, selectedDate);
            await assertCompletedRows(page, confirmed, [[taskName, "00:30:00"]], true, "50%");
            await page.click("セッション");
            await page.showPending(1);
            assert.doesNotMatch(await server.yaml(), /status: done/);
        }, { offlineAtStartup: true });
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.show("自動セッション");
            await page.click("一覧");
            await savedSchedule(page);
            await assertCompletedTaskHidden(page, selectedDate);
            await assertCompletedRows(page, confirmed, [[taskName, "00:30:00"]], true, "50%");
            await page.click("セッション");
            await page.showPending(1);
            await page.waitForSyncDisabled(false);
            await server.start();
            await page.setOffline(false);
            await page.dropSyncReply();
            await page.show("サーバーに接続できません");
            await page.showPending(1);
            await page.sync();
            await page.show("同期しました");
        }, { offlineAtStartup: true });
        const persisted = await server.yaml();
        assert.match(persisted, /status: done/);
        assert.match(persisted, /actual_work_seconds: 1800\b/);
        assert(persisted.includes(jst(confirmed)));
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

for (const [startOfDayTime, startOfDayMinutes, endOfDayOffsetMinutes] of [["06:00", 360, 360], ["01:30", 90, 0]]) {
test(`two splits in the same minute remain distinct across the ${startOfDayTime} logical day boundary`, {
    skip: !(chrome && serverBinary && cliBinary), timeout: 120_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-offline-completion-days-"));
    const profile = join(work, "profile");
    let server;
    try {
        server = await isolatedServer(work, 0, 3600, taskName, { startOfDayTime, endOfDayOffsetMinutes });
        await server.start();
        const date = jst(Date.now() - 24 * hour).slice(0, 10).replaceAll("/", "-");
        const boundary = Date.parse(date + "T" + startOfDayTime + ":00+09:00");
        const name = taskName + "-" + date.replaceAll("-", "") + "-" + jst(boundary - 40_000).slice(11, 16).replace(":", "");
        const splitRows = [[name, "00:00:03"], [name, "00:00:02"]];
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await page.click("設定");
            await prepareOffline(page);
            await savedSchedule(page);
            await page.setOffline(true);
            await server.stop();
            for (const [start, end, action] of [
                [-40, -38, "記録して分割"], [-25, -22, "記録して分割"], [-10, 0, "記録して完了"],
            ]) {
                await selectSavedTaskDate(page);
                await page.clock(boundary + start * 1000);
                await page.click(taskName + ": セッションに追加");
                await page.show(action);
                await page.clock(boundary + end * 1000);
                await page.click(action);
                await savedSchedule(page);
            }
            await page.clock(boundary + 10 * 24 * hour);
            await assertCompletedRows(page, boundary - 1000, splitRows, true, undefined, startOfDayMinutes);
            await assertCompletedRows(page, boundary, [[taskName, "00:00:10"]], true, undefined, startOfDayMinutes);
        });
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            await assertCompletedRows(page, boundary - 1000, splitRows, true, undefined, startOfDayMinutes);
            await page.click("セッション");
            await server.start();
            await page.setOffline(false);
            await page.sync();
            await page.show("同期しました");
            await page.click("一覧");
            await assertCompletedRows(page, boundary - 1000, splitRows, false, undefined, startOfDayMinutes);
            await assertCompletedRows(page, boundary, [[taskName, "00:00:10"]], false, undefined, startOfDayMinutes);
        }, { offlineAtStartup: true });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});
}

test("saved recurrence skips live in the list settings menu", {
    skip: !(chrome && serverBinary && cliBinary), timeout: 60_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-list-settings-"));
    let server;
    try {
        server = await isolatedServer(work);
        const deadlines = Array.from({ length: 10 }, (_, index) =>
            `    - "2025/01/${String(index + 1).padStart(2, "0")} 18:00:00"`);
        await appendFile(join(work, "tasks", "fixture", "project.yaml"), [
            "  repetition_interval_days: 7",
            "  repetition_anchor: deadline",
            '  repetition_start_time: "09:00:00"',
            '  repetition_deadline_time: "18:00:00"',
            "  skipped_occurrence_deadlines:",
            ...deadlines,
            "",
        ].join("\n"));
        await server.start();
        await withBrowser(join(work, "profile"), server.url, "Asia/Tokyo", async page => {
            await page.setViewport(320);
            await page.click("一覧");
            await until("initial skip settings", () => page.evaluate(
                "document.querySelector('.display-timezone-menu .skip-settings-toggle')?.textContent.includes('10')"
            ));
            const tableTop = () => page.evaluate("document.querySelector('.task-table').getBoundingClientRect().top");
            const originalTop = await tableTop();
            await page.click("設定");
            await page.evaluate("document.querySelector('.skip-settings-toggle').click()");
            await until("open skip settings", () => page.evaluate("document.querySelector('.skip-settings-toggle').getAttribute('aria-expanded') === 'true'"));
            assert.equal(await tableTop(), originalTop);
            assert(await page.evaluate(`(() => {
                const menu = document.querySelector(".display-timezone-menu");
                const last = menu.querySelector(".skip-setting:last-child button");
                if (menu.scrollHeight <= menu.clientHeight) return false;
                last.scrollIntoView({ block: "nearest" });
                return last.getBoundingClientRect().bottom <= menu.getBoundingClientRect().bottom &&
                    document.documentElement.scrollWidth === innerWidth;
            })()`));
            await page.click("設定");

            await page.click("セッション");
            await page.click("持ち歩きロック");
            await page.click("一覧");
            await page.click("設定");
            await page.evaluate("document.querySelector('.skip-settings-toggle').click()");
            await until("open skip settings", () => page.evaluate("document.querySelector('.skip-settings-toggle').getAttribute('aria-expanded') === 'true'"));
            assert(await page.evaluate("[...document.querySelectorAll('.skip-setting button')].every(button => button.disabled)"));
            await page.click("セッション");
            await page.click("通常モードへ戻す");
            await page.click("確認して解除");
            await page.click("一覧");
            await page.click("全て");
            await until("all task table after loading", () => page.evaluate("Boolean(document.querySelector('.all-task-table'))"));
            await page.click("設定");
            await page.evaluate("document.querySelector('.skip-settings-toggle').click()");
            await until("open skip settings", () => page.evaluate("document.querySelector('.skip-settings-toggle').getAttribute('aria-expanded') === 'true'"));
            for (let remaining = 10; remaining > 0; remaining--) {
                await page.click("取り消す");
                await until("saved skip count " + (remaining - 1), () => page.evaluate(`(() => {
                    if (document.querySelector("main[inert]")) return false;
                    const toggle = document.querySelector(".skip-settings-toggle");
                    return ${remaining === 1} ? !toggle : toggle?.textContent.includes("(${remaining - 1})");
                })()`));
            }
            assert.equal(await page.evaluate("document.querySelector('.display-timezone-settings').open"), true);
            assert.doesNotMatch(await server.yaml(), /skipped_occurrence_deadlines/);
        });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

async function seedDisplayTasks(work, count, startTimes = {}) {
    const tasks = Array.from({ length: count }, (_, index) => {
        const number = String(index + 1).padStart(3, "0");
        return [
            "    - name: Display fixture " + number,
            "      id: 00000000-0000-4000-8000-" + number.padStart(12, "0"),
            "      estimated_work_seconds: 60",
            '      create_time: "2025/01/01 07:00:00"',
            `      start_time: "${startTimes[index + 1] ?? "2025/01/01 07:00:00"}"`,
        ].join("\n");
    });
    await appendFile(join(work, "tasks", "fixture", "project.yaml"), "  children:\n" + tasks.join("\n") + "\n");
}

test("all tasks shows every acquired row without an extra display action", {
    skip: !(chrome && serverBinary && cliBinary), timeout: 90_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-list-all-"));
    let server;
    try {
        server = await isolatedServer(work);
        await seedDisplayTasks(work, 501);
        await server.start();
        await withBrowser(join(work, "profile"), server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await until("date buttons ready", () => page.evaluate("Boolean(document.querySelector('.date-pill:nth-child(2):not(:disabled)'))"));
            await page.click("全て");
            const endpoint = "/api/web_list_all_tasks";
            const renderedTasks = () => page.evaluate(
                "Array.from(document.querySelectorAll('.all-task-table .task-name'), row => row.textContent.match(/Display fixture \\d+/)?.[0]).filter(Boolean)"
            );
            const allRows = await until("all 501 tasks", async () => {
                const rows = await renderedTasks();
                if (new Set(rows).size === 501) return rows;
            });
            assert(allRows.includes("Display fixture 501"));
            assert.equal(page.requestCount(endpoint), 2);
            assert.equal(await page.evaluate("Boolean(document.querySelector('.all-tasks-more'))"), false);
            const search = async value => page.evaluate(`(() => {
                const field = document.querySelector(".task-name-filter-input");
                field.value = ${JSON.stringify(value)};
                field.dispatchEvent(new Event("input", { bubbles: true }));
            })()`);
            const expectRows = (label, expected) => until(label, async () => {
                const rows = await renderedTasks();
                return rows.length === expected.length && rows.every((name, index) => name === expected[index]);
            });
            await search("Display fixture");
            await expectRows("all matching rows", allRows);
            await search("fixture 501");
            await expectRows("task from the final page", allRows.filter(name => name === "Display fixture 501"));
            await page.click("検索文字列をクリア");
            await expectRows("all rows after clearing the search", allRows);
            const selectedDate = await page.evaluate("document.querySelector('.date-pill:nth-child(2)').title");
            await page.click(selectedDate);
            await until("daily task table", () => page.evaluate("Boolean(document.querySelector('.task-table:not(.all-task-table)')) && !document.querySelector('main[inert]')"));
            await page.click("全て");
            await expectRows("cached all rows on return", allRows);
            assert.equal(page.requestCount(endpoint), 2);
            await lockFromList(page);
            await startWhileLocked(page, "Display fixture 501");
        });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

test("offline all tasks shows only the saved week without requests", {
    skip: !(chrome && serverBinary && cliBinary), timeout: 120_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-offline-list-all-"));
    let server;
    try {
        server = await isolatedServer(work);
        const profile = join(work, "profile");
        await seedDisplayTasks(work, 502, {
            501: jst(Date.now() + 2 * 24 * hour),
            502: jst(Date.now() + 8 * 24 * hour),
        });
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await until("online dates ready", () => page.evaluate("Boolean(document.querySelector('.date-pill[title]:not(:disabled)'))"));
            await page.click("設定");
            await prepareOffline(page);
            await savedSchedule(page);
        });
        await server.stop();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            const calls = page.apiRequestCount();
            const allRows = () => page.evaluate(`Array.from(document.querySelectorAll(".all-task-table .task-row"),
                row => [row.querySelector(".schedule-date-time").textContent,
                    row.querySelector(".task-name").textContent.match(/Display fixture [0-9]+/)?.[0]])
                .filter(([, name]) => name)`);
            const selectAll = async () => {
                await page.click("全て");
                await until("offline all-tasks table", () => page.evaluate("Boolean(document.querySelector('.offline-shell .all-task-table'))"));
            };
            const filterBy = value => page.evaluate(`{
                const field = document.querySelector(".task-name-filter-input");
                field.value = ${JSON.stringify(value)};
                field.dispatchEvent(new Event("input", { bubbles: true }));
            }`);
            const selectDate = async () => {
                const selectedDate = await page.evaluate("document.querySelector('.date-pill[title]').title");
                await selectSavedDate(page, selectedDate);
                assert.equal(await page.evaluate("Boolean(document.querySelector('.all-task-table'))"), false);
            };

            await selectAll();
            const initial = await allRows();
            assert.equal(new Set(initial.map(([, name]) => name)).size, 501);
            assert(new Set(initial.map(([date]) => date)).size >= 2);
            assert.deepEqual(initial.map(([date]) => date), initial.map(([date]) => date).sort());
            assert(initial.some(([, name]) => name === "Display fixture 501"));
            assert(!initial.some(([, name]) => name === "Display fixture 502"));
            await filterBy("Display fixture");
            await until("all 501 offline search matches", async () =>
                (await allRows()).length === initial.length &&
                await page.evaluate("document.querySelector('.task-heading').getAttribute('aria-label') === 'タスク 501件'"));
            await filterBy("fixture 501");
            await until("filtered offline task", async () => {
                const rows = await allRows();
                return rows.length && rows.every(([, name]) => name === "Display fixture 501");
            });
            await page.click("検索文字列をクリア");
            await until("cleared offline filter", async () => (await allRows()).length === initial.length);
            await selectDate();
            await selectAll();
            await page.click("完了");
            await until("offline completed table", () => page.evaluate("Boolean(document.querySelector('.completed-list-view'))"));
            await page.click("予定");
            await until("offline daily table after mode change", () => page.evaluate("Boolean(document.querySelector('.task-table:not(.all-task-table)'))"));
            await selectAll();
            const selectedDate = await page.evaluate("document.querySelector('.date-pill[title]').title");
            await page.evaluate(`{
                const input = document.querySelector(".date-jump-input");
                input.value = ${JSON.stringify(selectedDate.replaceAll("-", "/"))};
                input.dispatchEvent(new Event("input", { bubbles: true }));
            }`);
            await page.click("入力した日付を表示");
            await until("offline daily table after date submit", () => page.evaluate("!document.querySelector('.all-task-table')"));
            await selectAll();
            await page.click("負荷");
            await page.click("日別負荷");
            await until("saved load date", () => page.evaluate("Boolean(document.querySelector('.load-day:not(:disabled)'))"));
            await page.evaluate("document.querySelector('.load-day:not(:disabled)').click()");
            await until("offline daily table after load date", () => page.evaluate("Boolean(document.querySelector('.task-table:not(.all-task-table)'))"));
            await selectAll();
            await lockFromList(page);
            await savedSchedule(page);
            await filterBy("fixture 001");
            await until("filtered first task while locked", () => page.evaluate(
                "document.querySelector('.all-task-table .task-heading')?.getAttribute('aria-label') === 'タスク 1件'"));
            await startWhileLocked(page, "Display fixture 001");
            await page.waitForSyncDisabled(true);
            await page.show("未送信0件");
            await page.click("設定");
            assert.equal(await page.evaluate("document.querySelector('.task-name-filter-input').value"), "");
            assert(await page.evaluate(`document.querySelector(
                '.all-task-table .session-start[aria-label="Display fixture 001: セッション追加済み"]')?.disabled`));
            assert.equal(page.apiRequestCount(), calls);
        }, { offlineAtStartup: true });
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            assert.equal(await page.evaluate("document.querySelector('.all-task-table')"), null);
            await page.click("全て");
            await until("offline all after restart", () => page.evaluate("document.querySelectorAll('.all-task-table .task-row').length >= 501"));
            await startWhileLocked(page, "Display fixture 501", 2);
            await page.click("通常モードへ戻す");
            await page.click("確認して解除");
            await page.click("Display fixture 001: 計測を破棄して解除");
            await until("only the second session remains", () => page.evaluate("document.querySelectorAll('.session-card').length === 1"));
            await page.click("計測を破棄して完了");
            await page.click("Display fixture 501: 計測を破棄して完了を確定");
            await savedSchedule(page);
            await expectTodaySchedule(page);
            await page.click("全て");
            await until("locally completed task disappears from offline all", () => page.evaluate(`Boolean(
                document.querySelector('.all-task-table .task-row')) &&
                !document.querySelector('.all-task-table').textContent.includes("Display fixture 501")`));
            assert.equal(page.apiRequestCount(), 0);
        }, { offlineAtStartup: true });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

async function expectRhoEquation(page, series, text) {
    const selector = JSON.stringify(".rho-equation." + series);
    await until(series + " equation contains " + text, () => page.evaluate(
        `document.querySelector(${selector})?.textContent.replace(/\\s+/g, " ").includes(${JSON.stringify(text)})`));
}

async function expectLoadTab(page, selected) {
    await until(selected + " is the only selected load tab", () => page.evaluate(`(() => {
        const tabs = [...document.querySelectorAll(".load-mode-tab")];
        return tabs.map(tab => tab.textContent).join("/") === "ρ推移/日別負荷/繰返負荷" &&
            tabs.every(tab => tab.getAttribute("aria-pressed") === String(tab.textContent === ${JSON.stringify(selected)}));
    })()`));
}

const rhoSelectedDate = "document.querySelector('.rho-selected-date')?.dateTime";

async function submitRhoDate(page, text) {
    await page.evaluate(`{
        const input = document.querySelector(".rho-date-controls .date-jump-input");
        input.value = ${JSON.stringify(text.replaceAll("-", "/"))};
        input.dispatchEvent(new Event("input", {bubbles:true}));
    }`);
    await page.click("入力した日付を表示");
}

async function expectRhoWeekday(page, weekday, colorToken) {
    await until("selected date weekday " + weekday, () => page.evaluate(`(() => {
        const controls = document.querySelector(".rho-date-controls");
        const label = controls?.querySelector(".rho-selected-date");
        const letter = label?.firstElementChild;
        if (!letter) return false;
        const reference = document.createElement("span");
        reference.style.color = ${JSON.stringify(colorToken ? "var(" + colorToken + ")" : "inherit")};
        controls.append(reference);
        const expected = getComputedStyle(reference).color;
        reference.remove();
        const stepperBounds = controls.querySelector(".date-stepper").getBoundingClientRect();
        const labelBounds = label.getBoundingClientRect();
        return label.textContent.endsWith(${JSON.stringify("(" + weekday + ")")}) &&
            getComputedStyle(letter).color === expected &&
            getComputedStyle(label).color === getComputedStyle(controls).color &&
            (labelBounds.left >= stepperBounds.right || labelBounds.top >= stepperBounds.bottom) &&
            labelBounds.right <= document.documentElement.clientWidth;
    })()`));
}

test("load tabs share the refresh button position, size and touch target", {
    skip: !(chrome && serverBinary), timeout: 90_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-load-toolbar-"));
    const server = await isolatedServer(work);
    try {
        await server.start();
        await withBrowser(join(work, "profile"), server.url, "Asia/Tokyo", async page => {
            await page.click("負荷");
            for (const [width, height] of [[1024, 1100], [390, 760]]) {
                await page.setViewport(width, height);
                let dailyBounds;
                for (const tab of ["日別負荷", "繰返負荷", "ρ推移"]) {
                    await page.click(tab);
                    const visible = await until(tab + " refresh button", () => page.evaluate(`(() => {
                        if (document.querySelector('.load-mode-tab[aria-pressed=true]')?.textContent !== ${JSON.stringify(tab)}) return;
                        const buttons = [...document.querySelectorAll('.load-view button')].filter(button =>
                            button.textContent.trim() === "更新" && !button.disabled && button.getClientRects().length);
                        return buttons.length && buttons.map(button => {
                            const bounds = element => {
                                const {x, y, width, height} = element.getBoundingClientRect();
                                return [x, y, width, height];
                            };
                            return {inToolbar: !!button.closest('.load-toolbar'), target: bounds(button),
                                face: bounds(button.querySelector('span') ?? button)};
                        });
                    })()`));
                    assert.equal(visible.length, 1, tab);
                    const [button] = visible;
                    assert.ok(button.inToolbar, tab + " refresh belongs in the heading row");
                    if (tab === "日別負荷") dailyBounds = button;
                    else assert.deepEqual(button, dailyBounds, tab + " at " + width + "×" + height);
                }
            }
        });
    } finally {
        await server.stop();
        await rm(work, { recursive: true, force: true });
    }
});

test("mobile rho history supports date selection, chart inspection and cached dates", {
    skip: !(chrome && serverBinary), timeout: 90_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-rho-mobile-"));
    let server;
    try {
        server = await isolatedServer(work);
        await writeFile(join(work, "config.yaml"), "busy_time_slots_yaml_path: slots.yaml\nend_of_day_offset_minutes: 30\n");
        await appendFile(join(work, "tasks/fixture/project.yaml"), `  children:
    - name: 終端後に完了する単発工程
      id: 1b7275f8-23b5-4f65-81ea-c86484f88801
      estimated_work_seconds: 1006
      actual_work_seconds: 1
      status: done
      end_time: "2025/01/05 00:40:00"
      create_time: "2025/01/04 06:00:00"
      start_time: "2025/01/04 06:00:00"
    - name: 見積もりゼロで61秒作業する工程
      id: 762a67d5-3b33-4041-b121-ef7cab42b57d
      estimated_work_seconds: 0
      actual_work_seconds: 61
      status: done
      end_time: "2025/01/03 00:27:16"
      create_time: "2025/01/02 06:00:00"
      start_time: "2025/01/02 06:00:00"
    - name: 反復工程の設定
      id: d9ba1363-882b-4128-8566-1974633a77d1
      repetition_interval_days: 7
      children:
        - name: 終端後に完了する反復工程
          id: 10354f71-961b-46ad-b995-b0da7a56bd65
          estimated_work_seconds: 2679
          actual_work_seconds: 1
          status: done
          end_time: "2025/01/05 00:41:00"
          create_time: "2025/01/04 06:00:00"
          start_time: "2025/01/04 06:00:00"
        - name: 終端前に完了する反復工程
          id: 07db49ec-85cb-462f-a56b-f91fd018409d
          estimated_work_seconds: 3741
          actual_work_seconds: 1
          status: done
          end_time: "2025/01/03 00:26:48"
          create_time: "2025/01/02 06:00:00"
          start_time: "2025/01/02 06:00:00"
`);
        const nextLogicalDay = new Date(Date.now() + 3*hour);
        nextLogicalDay.setUTCDate(nextLogicalDay.getUTCDate()+1);
        const tomorrow = nextLogicalDay.toISOString().slice(0,10);
        const futureProject = join(work, "tasks/future-fixture");
        await mkdir(futureProject);
        await writeFile(join(futureProject, "project.yaml"), `project:
  name: 予測予約の作業配賦
  id: 453e253d-5356-4c58-b47c-292076091916
  estimated_work_seconds: 1200
  actual_work_seconds: 300
  fixed_start: true
  create_time: "2025/01/01 07:00:00"
  start_time: "${tomorrow.replaceAll("-", "/")} 08:00:00"
  deadline_time: "${tomorrow.replaceAll("-", "/")} 09:00:00"
`);
        await server.start();
        await withBrowser(join(work, "profile"), server.url, "Asia/Tokyo", async page => {
            await page.setViewport(390);
            const endpoint = "/api/web_rho_history";
            await until("current history fetched in background", () => page.requestCount(endpoint) > 0);
            await page.click("一覧");
            const pills = "[...document.querySelectorAll('.date-pill[title]')].map(button => button.title)";
            const listDays = await until("eight scheduled date buttons", async () => {
                const dates = await page.evaluate(pills);
                return dates.length === 8 && dates;
            });
            const initialRequests = page.requestCount(endpoint);
            await page.click("負荷");
            await expectLoadTab(page, "日別負荷");
            await page.show("今日から14日の負荷");
            assert.equal(page.requestCount(endpoint), initialRequests);
            await page.click("ρ推移");
            await until("current history rendered", () => page.evaluate(
                `!!document.querySelector(".rho-observed") || document.body.innerText.includes("対象タスクなし")`));
            assert.equal(page.requestCount(endpoint), initialRequests);
            assert.deepEqual(await page.evaluate(pills), listDays);
            assert.equal(await page.evaluate("document.querySelectorAll('.date-pills .date-pill').length"), 8);
            const initialApiRequests = page.apiRequestCount();
            await submitRhoDate(page, "2/30");
            await page.show("有効な日付を入力してください。");
            assert.equal(await page.evaluate(rhoSelectedDate), listDays[0]);
            assert.equal(page.apiRequestCount(), initialApiRequests);
            await submitRhoDate(page, "2025-01-04");
            const expectGraph = () => until("historical chart rendered", () => page.evaluate(
                `${rhoSelectedDate} === '2025-01-04' &&
                Number(document.querySelector('.rho-time-picker input')?.min) === Date.parse('2025-01-04T06:00:00+09:00') / 1000 &&
                !!document.querySelector('.rho-plot') && !document.querySelector('.rho-observed')`));
            await expectGraph();

            for (const width of [1024, 320, 390]) {
                await page.setViewport(width);
                await expectRhoWeekday(page, "土", "--blue");
                await until("chart and equations fit viewport " + width, () => page.evaluate(`(() => {
                    const bounds = document.querySelector('.rho-plot').getBoundingClientRect();
                    const [clock, status] = [...document.querySelector(".rho-readout-time").children]
                        .map(node => node.getBoundingClientRect());
                    const rows = [...document.querySelectorAll(".rho-equation-terms")];
                    return rows.length === 2 && rows.every(row => {
                        const [num, den, result] = [...row.children].map(node => node.getBoundingClientRect());
                        return ${width} <= 390
                            ? den.top >= num.bottom - 1 && result.top >= den.bottom - 1
                            : Math.abs(num.top - den.top) < 1 && Math.abs(den.top - result.top) < 1;
                    }) && Math.abs(clock.bottom - status.bottom) < 1 && clock.right <= status.left &&
                        bounds.width > 100 && bounds.left >= 0 && bounds.right <= ${width} &&
                        document.documentElement.scrollWidth === ${width};
                })()`));
            }
            assert.deepEqual(
                await page.evaluate("[...document.querySelectorAll('.rho-scale span')].map(tick => tick.textContent)"),
                ["≧1.1", "1.0", "0.7", "0.0"],
            );
            const calls = page.requestCount(endpoint);
            const [x,y] = await page.evaluate(`(() => {
                const plot = document.querySelector(".rho-plot");
                plot.scrollIntoView({block:"center"});
                const bounds = plot.getBoundingClientRect();
                return [bounds.left+1, bounds.top+12];
            })()`);
            await page.tap(x,y);
            await expectRhoEquation(page, "one", "= (0.28 + 0.00)");
            const inputTime = "document.querySelector('.rho-time-picker input')";
            await until("touch selects a time near day start", () => page.evaluate(
                `Number(${inputTime}.value) - Number(${inputTime}.min) < 3600`));
            const selected = await page.evaluate(`Number(${inputTime}.value)`);
            await page.evaluate(`${inputTime}.focus()`);
            await page.arrowRight();
            await until("keyboard advances selected time one second", () =>
                page.evaluate(`Number(${inputTime}.value) === ${selected+1}`));
            const oracleTime = Date.parse("2025-01-05T00:06:37+09:00") / 1000;
            await page.evaluate(`{
                const input = ${inputTime};
                input.value = ${oracleTime};
                input.dispatchEvent(new Event("input", {bubbles:true}));
            }`);
            await page.show("24:06:37");
            await expectRhoEquation(page, "rep", "rep ρ = (0.28 + 0.74) / (0.28 + 0.74 - 0 - 38/60) = 2.63, Lq = inf");
            await expectRhoEquation(page, "one", "one ρ = (0.28 + 0.00) / (0.28 + 0.00 - 0 - 38/60) = inf, Lq = inf");
            assert.deepEqual(await page.evaluate(`(() => {
                const x = document.querySelector(".rho-selected").x1.baseVal.value;
                const y = document.querySelector(".rho-grid").y1.baseVal.value;
                const point = new DOMPoint(x, y);
                return [...document.querySelectorAll(".rho-line:not(.forecast)")].map(path => path.isPointInStroke(point));
            })()`), [true, true], "both 2.63 and infinity lie on the ≧1.1 grid line");
            assert.doesNotMatch(await page.evaluate("document.querySelector('.rho-readout').innerText"), /単発残量|反復残量|残り利用可能時間/);
            assert.equal(page.requestCount(endpoint), calls, "inspecting the chart needs no requests");

            await page.setViewport(320);
            const [previousX, previousY] = await page.evaluate(`(() => {
                const previous = document.querySelector(".date-stepper > button");
                previous.scrollIntoView({block:"center"});
                const {left, top, width, height} = previous.getBoundingClientRect();
                return [left + width / 2, top + height / 2];
            })()`);
            await page.tap(previousX, previousY);
            await until("previous day touch target is at least 44px", () => page.evaluate(
                "document.querySelector('.date-stepper > button').getBoundingClientRect().height >= 44"));
            await page.show("対象タスクなし");
            await expectRhoWeekday(page, "金");
            await page.click("翌日");
            await expectGraph();
            assert.equal(page.requestCount(endpoint), calls+2, "both historical date changes refresh the chart");
            const scheduledCalls = page.requestCount("/api/web_list_tasks");
            const loadCalls = page.requestCount("/api/web_load_band");
            await page.click("更新");
            await until("manual refresh fetched", () => page.requestCount(endpoint) === calls+3);
            await until("manual refresh applied", () => page.evaluate("!document.querySelector('main[inert]')"));
            await expectGraph();
            assert.equal(page.requestCount("/api/web_list_tasks"), scheduledCalls+1);
            assert.equal(page.requestCount("/api/web_load_band"), loadCalls+1);
            await page.click(tomorrow);
            await until("future chart uses only forecast lines", () => page.evaluate(`(() => {
                const plot = document.querySelector(".rho-plot");
                return ${rhoSelectedDate} === "${tomorrow}" &&
                    !!plot?.querySelector(".rho-forecast-background") &&
                    !plot.querySelector(".rho-observed") &&
                    !plot.querySelector(".rho-line.rep:not(.forecast)").getAttribute("d") &&
                    !!plot.querySelector(".rho-line.one.forecast").getAttribute("d");
            })()`));
            await page.show("06:00:00");
            for (const width of [320,390]) {
                await page.setViewport(width);
                assert.equal(await page.evaluate(`document.documentElement.scrollWidth <= ${width}`), true);
            }
            const futureCalls = page.requestCount(endpoint);
            const futureTime = Date.parse(tomorrow+"T08:30:00+09:00") / 1000;
            await page.evaluate(`{
                const slider = ${inputTime};
                slider.value = ${futureTime};
                slider.dispatchEvent(new Event("input", {bubbles:true}));
            }`);
            await page.show("08:30:00");
            await until("future readout identifies forecast", () => page.evaluate(
                `document.querySelector(".rho-readout").textContent.includes("予測")`));
            assert.equal(page.requestCount(endpoint), futureCalls);
            await page.click("前日");
            await until("today retains observation boundary", () => page.evaluate(
                `!!document.querySelector(".rho-observed") || document.body.innerText.includes("対象タスクなし")`));
            await page.click("翌日");
            await until("future chart refreshed", () => page.evaluate(
                `${rhoSelectedDate} === "${tomorrow}" && !!document.querySelector(".rho-forecast-background")`));
            assert.equal(page.requestCount(endpoint), futureCalls+2, "both current and future date changes refresh the chart");
            await page.click("作成");
            await page.show("新しいタスク");
            await page.evaluate(`{
                const name = document.querySelector("#create-task-name");
                name.value = "予測更新の検証工程";
                name.dispatchEvent(new Event("input", {bubbles:true}));
            }`);
            await page.click("タスクを作成");
            await until("task mutation succeeded", () => page.evaluate(
                `!!document.querySelector(".create-task-success")?.textContent`));
            await page.click("負荷");
            await expectLoadTab(page, "日別負荷");
            const beforeRefresh = page.requestCount(endpoint);
            await page.click("更新");
            await until("shared date reloads after task mutation", () => page.requestCount(endpoint) === beforeRefresh+1);
            await until("post-mutation refresh applied", () => page.evaluate("!document.querySelector('main[inert]')"));
            await page.click("ρ推移");
            const afterMutation = page.requestCount(endpoint);
            await submitRhoDate(page, "2025-01-04");
            await until("historical chart fetched after task mutation", () => page.requestCount(endpoint) === afterMutation+1);
            await expectGraph();

            const lastDate = new Date(Date.parse(listDays[0]) + 27 * 24 * hour).toISOString().slice(0, 10);
            await submitRhoDate(page, lastDate);
            await until("last future date disables next button", () => page.evaluate(`(() => {
                const next = [...document.querySelectorAll(".rho-date-controls button")].find(button => button.textContent === "翌日");
                return ${rhoSelectedDate} === "${lastDate}" && next?.disabled
                    && !document.querySelector("main[inert]");
            })()`));

            const outside = new Date(Date.parse(lastDate) + 24 * hour).toISOString().slice(0, 10);
            const beforeOutside = page.requestCount(endpoint);
            await submitRhoDate(page, outside);
            await page.show("対象範囲外です。");
            await until("out-of-range selection settles", () => page.evaluate(
                `${rhoSelectedDate} === "${outside}" && !document.querySelector("main[inert]")`));
            assert.equal(page.requestCount(endpoint), beforeOutside);

            await submitRhoDate(page, "2025-01-02");
            const midnight = Date.parse("2025-01-03T00:00:00+09:00") / 1000;
            await until("historical day ending at 24:30 loaded", () =>
                page.evaluate(`Number(${inputTime}?.max) === ${midnight + 1800}`));
            await page.setViewport(320);
            await until("the crossing and unframed trough fit at the right edge", () => page.evaluate(`(() => {
                const plot = document.querySelector(".rho-plot").getBoundingClientRect();
                const spans = [...document.querySelectorAll(".rho-times li span")]
                    .filter(span => span.textContent.endsWith("24:26"));
                const labels = spans.map(span => span.textContent);
                if (labels.join(" ") !== "⓪24:26 ∨24:26") return false;
                const stroke = getComputedStyle(document.querySelector(".rho-line.rep")).stroke;
                const boxes = spans.map(span => span.getBoundingClientRect());
                return getComputedStyle(spans[0]).borderTopColor === stroke &&
                    getComputedStyle(spans[1]).borderTopStyle === "none" && spans.every((span, i) =>
                    boxes[i].left >= plot.left - 1 && boxes[i].right <= plot.right + 1 &&
                    (i === 0 || boxes[i - 1].bottom <= boxes[i].top));
            })()`));
            for (const [offset, time, rep] of [
                [0, "24:00:00", "2.08"],
                [1741, "24:29:01", "0.00"],
                [1800, "24:30:00", "0.00"],
            ]) {
                await page.evaluate(`{
                    const slider = ${inputTime};
                    slider.value = ${midnight + offset};
                    slider.dispatchEvent(new Event("input", {bubbles:true}));
                }`);
                await page.show(time);
                await expectRhoEquation(page, "rep", `= ${rep}, Lq = ${offset === 0 ? "inf" : "0.0"}`);
                await expectRhoEquation(page, "one", "= 0.00, Lq = 0.0");
            }
            await submitRhoDate(page, "2025-01-05");
            await expectRhoWeekday(page, "日", "--red");
            await until("Sunday refresh applied", () => page.evaluate("!document.querySelector('main[inert]')"));
            await page.click("翌日");
            await expectRhoWeekday(page, "月");
        });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive:true, force:true,maxRetries:3 }); }
    }
});

test("offline rho shows the saved week without server reads", {
    skip: !(chrome && serverBinary), timeout: 90_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-saved-rho-"));
    const profile = join(work, "profile");
    let server;
    try {
        server = await isolatedServer(work);
        const tomorrow = new Date(Date.now() + 27 * hour).toISOString().slice(0, 10);
        const path = join(work, "tasks/fixture/project.yaml");
        await writeFile(path, (await readFile(path, "utf8")).replace(
            'start_time: "2025/01/01 07:00:00"',
            `fixed_start: true\n  start_time: "${tomorrow.replaceAll("-", "/")} 10:00:00"\n  deadline_time: "${tomorrow.replaceAll("-", "/")} 11:00:00"`,
        ));
        await appendFile(path, `  children:
    - name: 保存日に完了済みの工程
      id: 5c35dac5-a171-4a83-9760-3b43ee9715e3
      estimated_work_seconds: 60
      actual_work_seconds: 60
      status: done
      start_time: "2025/01/01 07:00:00"
      end_time: "${jst(Date.now())}"
`);
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await page.click("設定");
            await prepareOffline(page);
            await savedSchedule(page);
        });
        const expectedBeforeCompletion = "= (1.00 + 0.00) / (1.00 + 0.00 + 23 + 0/60) = 0.04, Lq = 0.0";
        const expectSingleTaskEquations = async (page, formula) => {
            for (const series of ["rep", "one"]) await expectRhoEquation(page, series, formula);
        };
        const openCompletedTomorrow = async page => {
            await page.click("負荷");
            await expectLoadTab(page, "ρ推移");
            assert.equal(await page.evaluate(rhoSelectedDate), tomorrow);
            await expectSingleTaskEquations(page, "= (0.00 + 0.00) / (0.00 + 0.00 + 24 + 0/60) = 0.00, Lq = 0.0");
        };
        await server.stop();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            const calls = page.apiRequestCount();
            await page.click("負荷");
            await expectLoadTab(page, "ρ推移");
            await until("offline rho date controls", () => page.evaluate("!!document.querySelector('.rho-date-controls')"));
            assert.equal(await page.evaluate(`[...document.querySelectorAll('.load-view button')]
                .some(button => button.textContent === '更新' && button.getClientRects().length)`), false);
            assert.doesNotMatch(await page.evaluate("document.querySelector('.load-view').innerText"), /保存時点/);
            const days = await page.evaluate("[...document.querySelectorAll('.date-pills .date-pill')].map(button => button.title)");
            const first = days[0];
            const last = days.at(-1);
            assert.equal(days.length, 7);
            assert.equal(await page.evaluate(rhoSelectedDate), first);
            assert.equal(Date.parse(last) - Date.parse(first), 6 * 24 * hour);
            assert.equal(await page.evaluate("document.querySelector('.date-stepper button').disabled"), true);
            const savedMarker = "document.querySelector('line.rho-saved-time')";
            const marker = "document.querySelector('line.rho-now')";
            const slider = "document.querySelector('.rho-time-picker input')";
            const [min, max] = await page.evaluate(`[Number(${slider}.min), Number(${slider}.max)]`);
            const savedX = await page.evaluate(`${savedMarker}.getAttribute("x1")`);
            const saved = min + Math.round(Number(savedX) * (max - min) / 1000);
            await page.clock(saved * 1000);
            await until("both time markers coincide at the saved second", () => page.evaluate(
                `!!${marker} && ${marker}.getAttribute("x1") === ${savedMarker}.getAttribute("x1")`));
            const moved = saved + 60 < max ? saved + 60 : saved - 60;
            await page.clock(moved * 1000);
            await until("current marker moves to the clock", () => page.evaluate(
                `!!${marker} && Math.abs(Number(${marker}.getAttribute("x1")) - ${1000 * (moved - min) / (max - min)}) < 0.000001`));
            await page.click("日別負荷");
            await expectLoadTab(page, "日別負荷");
            await page.click("一覧");
            await page.click("負荷");
            await expectLoadTab(page, "ρ推移");
            await until("slider starts at current time", () => page.evaluate(`${slider}?.valueAsNumber === ${moved}`));
            const later = moved + 1 < max ? moved + 1 : moved - 1;
            await page.clock(later * 1000);
            await until("only the current marker moves", () => page.evaluate(
                `!!${marker} && Math.abs(Number(${marker}.getAttribute("x1")) - ${1000 * (later - min) / (max - min)}) < 0.000001`));
            assert.equal(await page.evaluate(`${savedMarker}.getAttribute("x1")`), savedX);
            assert.equal(await page.evaluate(`${slider}.valueAsNumber`), moved);
            await page.click("翌日");
            await page.show("06:00:00");
            await expectSingleTaskEquations(page, expectedBeforeCompletion);
            assert.equal(await page.evaluate(rhoSelectedDate), tomorrow);
            const [start, end] = await page.evaluate(`(() => {
                const slider = document.querySelector(".rho-time-picker input");
                return [Number(slider.min), Number(slider.max)];
            })()`);
            assert.equal(await page.evaluate(`!!${savedMarker}`), false);
            assert.equal(await page.evaluate(`!!${marker}`), false);
            for (const time of [start, start + 60]) {
                await page.clock(time * 1000);
                const x = 1000 * (time - start) / (end - start);
                await until("current-time line at " + time, () => page.evaluate(
                    `!!${marker} && Math.abs(Number(${marker}.getAttribute("x1")) - ${x}) < 0.000001`
                ));
                assert.equal(await page.evaluate("document.querySelector('.rho-time-picker input').value"), String(start));
                await expectSingleTaskEquations(page, expectedBeforeCompletion);
            }
            await page.click("一覧");
            await until("list follows the graph date", () => page.evaluate(
                `document.querySelector('.date-pill[aria-pressed=true]')?.title === "${tomorrow}"`));
            await page.show(taskName);
            assert.equal(await page.evaluate("document.querySelector('.date-jump-input').value"),
                tomorrow.split("-").map(Number).join("/"));
            await page.click("負荷");
            await expectLoadTab(page, "ρ推移");
            await until("reopening preserves the shared logical day", () => page.evaluate(
                `${rhoSelectedDate} === "${tomorrow}" && ${slider}?.valueAsNumber === ${start + 60}`));
            await page.click("前日");
            await until("past day selects the end of its graph", () => page.evaluate(
                `${rhoSelectedDate} === "${first}" && ${slider}?.value === ${slider}?.max`));
            await page.click("翌日");
            await until("returning to today uses the clock", () => page.evaluate(
                `${rhoSelectedDate} === "${tomorrow}" && ${slider}?.valueAsNumber === ${start + 60}`));
            await page.clock((start + 24 * 3600) * 1000);
            await until("current-time line leaves the selected logical day", () => page.evaluate(`!${marker}`));
            await page.clock(Date.now());
            await page.click("前日");
            await until("the offline clock returns to the saved first day", () => page.evaluate(
                `${rhoSelectedDate} === "${first}" && !!${marker}`));
            await page.click("翌日");
            for (const expected of days.slice(2)) {
                await page.click("翌日");
                await until("saved rho date " + expected, async () => (await page.evaluate(rhoSelectedDate)) === expected);
            }
            await page.show("対象タスクなし");
            assert.equal(await page.evaluate(rhoSelectedDate), last);
            assert.equal(await page.evaluate("document.querySelector('.date-stepper > button:last-child').disabled"), true);
            await page.click("一覧");
            await until("saved day with no tasks shows an empty table", () => page.evaluate(
                "!!document.querySelector('.task-table') && !document.querySelector('.task-row') && !document.body.innerText.includes('この日のデータは保存されていません')"));
            await selectSavedDate(page, tomorrow);
            await page.click(taskName + ": セッションに追加");
            await page.click("計測を破棄して完了");
            await page.click(taskName + ": 計測を破棄して完了を確定");
            await savedSchedule(page);
            await expectTodaySchedule(page);
            await selectSavedDate(page, tomorrow);
            await openCompletedTomorrow(page);
            assert.equal(page.apiRequestCount(), calls);
            await page.sync();
            await page.show("サーバーに接続できません");
        }, { offlineAtStartup: true });

        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            const calls = page.apiRequestCount();
            await openCompletedTomorrow(page);
            assert.equal(page.apiRequestCount(), calls);

            // A changed server actual causes the retained completion to conflict on sync.
            await writeFile(path, (await readFile(path, "utf8")).replace("actual_work_seconds: 0", "actual_work_seconds: 600"));
            await server.start();
            await page.setOffline(false);
            await page.sync();
            await page.show("要確認・");
            await page.waitForSyncDisabled(false);
            await openCompletedTomorrow(page);
            await page.click("手動で確認した記録を削除");
            await page.click("削除を確定");
            await expectSingleTaskEquations(page, "= (0.83 + 0.00) / (0.83 + 0.00 + 23 + 10/60) = 0.03, Lq = 0.0");
        }, { offlineAtStartup: true });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

const taskSearchIsFocused = page => page.evaluate(
    "document.activeElement?.matches('.task-name-filter-input') === true");

function expectTaskSearchFocus(page) {
    return until("task name search focus", () => taskSearchIsFocused(page));
}

const activeTab = page => page.evaluate("document.querySelector('.tabs .is-selected')?.textContent");

function focusControl(page, selector) {
    const target = JSON.stringify(selector);
    return until("focus on " + selector, () => page.evaluate(`(() => {
        document.querySelector(${target})?.focus();
        return document.activeElement?.matches(${target}) === true;
    })()`));
}

function dispatchTabShortcut(page, key, { composing = false } = {}) {
    return page.evaluate(`!document.activeElement.dispatchEvent(new KeyboardEvent("keydown", {
        key: ${JSON.stringify(key)}, ctrlKey: true, shiftKey: true, isComposing: ${composing},
        bubbles: true, cancelable: true, composed: true,
    }))`);
}

async function expectTabShortcut(page, key, tab) {
    assert.equal(await dispatchTabShortcut(page, key), true, `Ctrl+Shift+${key} is handled`);
    await until(tab + " selected by shortcut", async () => await activeTab(page) === tab);
}

test("online tab shortcuts work in focused text fields", {
    skip: !(chrome && serverBinary), timeout: 90_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-tab-shortcuts-"));
    const server = await isolatedServer(work);
    try {
        await server.start();
        await withBrowser(join(work, "profile"), server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await focusControl(page, ".date-jump-input");
            await expectTabShortcut(page, "L", "負荷");

            for (const [key, tab] of [["H", "セッション"], ["ArrowLeft", "セッション"],
                ["L", "負荷"], ["ArrowRight", "負荷"]]) {
                await page.click("一覧");
                await expectTaskSearchFocus(page);
                await expectTabShortcut(page, key, tab);
            }

            await page.click("一覧");
            await expectTaskSearchFocus(page);
            assert.equal(await dispatchTabShortcut(page, "L", { composing: true }), false);
            assert.equal(await dispatchTabShortcut(page, "ArrowDown"), false);
            assert.equal(await activeTab(page), "一覧");

            await focusControl(page, ".deviation-sort input[type=checkbox]");
            assert.equal(await dispatchTabShortcut(page, "L"), false);
            assert.equal(await activeTab(page), "一覧");

            await page.click("作成");
            await focusControl(page, "#create-task-minutes");
            await expectTabShortcut(page, "H", "負荷");

            await page.click("一覧");
            await page.click("設定");
            await page.click("タイムゾーンを選ぶ…");
            await focusControl(page, ".display-timezone-settings input[type=search]");
            await expectTabShortcut(page, "L", "負荷");
        });
    } finally {
        try { await server.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

test("online task name search takes focus once per list entry", {
    skip: !(chrome && serverBinary), timeout: 90_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-list-focus-"));
    const profile = join(work, "profile");
    const server = await isolatedServer(work);
    try {
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await expectTaskSearchFocus(page);
            const nextDate = await until("online list ready", () => page.evaluate(`
                !document.querySelector('.background-refresh-status, main[inert]') &&
                document.querySelector('.date-pill[title][aria-pressed=false]:not(:disabled)')?.title`));

            await page.evaluate("document.querySelector('.date-jump-input').focus()");
            await page.click("一覧");
            assert.equal(await page.evaluate("document.activeElement?.matches('.date-jump-input')"), true);
            const listRequests = page.requestCount("/api/web_list_tasks");
            await page.click(nextDate);
            await until("another date selected", () => page.requestCount("/api/web_list_tasks") > listRequests &&
                page.evaluate(`!document.querySelector('main[inert]') &&
                    document.querySelector('.date-pill[aria-pressed=true]')?.title === ${JSON.stringify(nextDate)}`));
            assert.equal(await taskSearchIsFocused(page), false);

            await page.click("完了");
            await until("completed list ready", () => page.evaluate(
                "!document.querySelector('main[inert]') && Boolean(document.querySelector('.completed-report-summary'))"));
            assert.equal(await taskSearchIsFocused(page), false);
            await page.click("セッション");
            await page.whileResponseHeld("/api/web_list_tasks", () => page.click("一覧"), async () => {
                await until("scheduled list behind the overlay", () => page.evaluate(
                    "Boolean(document.querySelector('main[inert] .task-name-filter-input'))"));
                assert.equal(await taskSearchIsFocused(page), false);
                assert.equal(await dispatchTabShortcut(page, "L"), false);
                assert.equal(await activeTab(page), "一覧");
            });
            await expectTaskSearchFocus(page);
        });
        await withBrowser(profile, server.url, "Asia/Tokyo", expectTaskSearchFocus);
    } finally {
        try { await server.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

test("list search skips automatic focus on Android, iPad and iPhone and keeps it on touch PCs", {
    skip: !(chrome && serverBinary), timeout: 120_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-list-device-focus-"));
    const server = await isolatedServer(work);
    const iPad = { platform: "MacIntel", userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X)", maxTouchPoints: 5 };
    const iPhone = { platform: "iPhone", userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS)", maxTouchPoints: 5 };
    const devices = [
        ["Android", { platform: "Linux aarch64", userAgent: "Mozilla/5.0 (Linux; Android 10; K)", maxTouchPoints: 5 }, 412, false],
        ["Android desktop site", { platform: "Linux armv81", userAgent: "Mozilla/5.0 (X11; Linux x86_64)", maxTouchPoints: 5 }, 1024, false],
        ["iPad", iPad, 1024, false],
        ["iPhone", iPhone, 390, false],
        ["touch PC", { platform: "Win32", userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)", maxTouchPoints: 5 }, 1024, true],
    ];
    async function expectNoAutomaticFocus(page, device) {
        await until("usable list search", () => page.evaluate(
            "!!document.querySelector('main:not([inert]) .task-name-filter-input')"));
        await page.evaluate("new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))");
        assert.equal(await taskSearchIsFocused(page), false, device);
    }
    async function tapSearch(page) {
        const [x, y] = await page.evaluate(`(() => {
            const rect = document.querySelector('.task-name-filter-input').getBoundingClientRect();
            return [rect.x + rect.width / 2, rect.y + rect.height / 2];
        })()`);
        await page.tap(x, y);
        await expectTaskSearchFocus(page);
    }
    try {
        await server.start();
        for (const [device, navigatorOverrides, viewportWidth, autofocus] of devices) {
            const profile = join(work, device);
            const options = { navigatorOverrides, viewportWidth };
            await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
                await page.click("一覧");
                if (autofocus) await expectTaskSearchFocus(page);
                else {
                    await expectNoAutomaticFocus(page, device);
                    await tapSearch(page);
                }
                await until("saved list tab for " + device, () => page.evaluate(
                    `JSON.parse(localStorage.getItem('schronu_web.view_state.v1'))?.active_tab === 'list'`));
            }, options);
            const restoredOptions = navigatorOverrides === iPhone
                ? { ...options, navigatorOverrides: { ...iPhone, userAgent: iPad.userAgent } }
                : options;
            await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
                if (autofocus) await expectTaskSearchFocus(page);
                else await expectNoAutomaticFocus(page, device + " restored");
                if (navigatorOverrides === iPad) {
                    await page.click("設定");
                    await prepareOffline(page);
                    await savedSchedule(page);
                    await page.click("セッション");
                    await page.click("一覧");
                    await expectNoAutomaticFocus(page, "offline iPad");
                    await tapSearch(page);
                }
            }, restoredOptions);
        }
        await server.stop();
        await withBrowser(join(work, "iPad"), server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            await expectNoAutomaticFocus(page, "offline iPad restored");
            await tapSearch(page);
            assert.equal(page.apiRequestCount(), 0);
        }, { offlineAtStartup: true, navigatorOverrides: iPad, viewportWidth: 1024 });
    } finally {
        try { await server.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});

test("shared dates, local controls and completion mode survive offline restart and sync", {
    skip: !(chrome && serverBinary), timeout: 120_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-offline-view-"));
    const profile = join(work, "profile");
    const outside = "2025-01-04";
    const dateField = ".date-jump-input";
    const filterField = ".task-name-filter-input";
    const fill = (page, selector, text) => page.evaluate(`{
        const input = document.querySelector(${JSON.stringify(selector)});
        input.value = ${JSON.stringify(text)};
        input.dispatchEvent(new Event("input", { bubbles: true }));
    }`);
    const value = (page, selector) => page.evaluate(`document.querySelector(${JSON.stringify(selector)})?.value`);
    let server;
    let first;
    let second;
    try {
        server = await isolatedServer(work);
        await appendFile(join(work, "tasks/fixture/project.yaml"), [
            "  repetition_interval_days: 7", "  repetition_anchor: deadline",
            '  repetition_deadline_time: "18:00:00"', "  skipped_occurrence_deadlines:",
            '    - "2025/01/01 18:00:00"', "",
        ].join("\n"));
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await until("online date buttons ready", () => page.evaluate(
                "document.querySelectorAll('.date-pill[title]:not(:disabled)').length >= 2"));
            [first, second] = await page.evaluate("Array.from(document.querySelectorAll('.date-pill[title]'), b => b.title)");
            await page.click(second);
            await until("second day selected", () => page.evaluate(
                `document.querySelector('.date-pill[aria-pressed=true]')?.title === "${second}" && !document.querySelector('main[inert]')`));
            await fill(page, filterField, "検索条件");
            await page.click("設定");
            await prepareOffline(page);
            await savedSchedule(page);
            assert.equal(await value(page, filterField), "検索条件");
            await page.setOffline(true);
            await server.stop();
            const calls = page.apiRequestCount();
            await page.click("設定");
            await until("one saved skip setting", () => page.evaluate("document.querySelector('.skip-settings-toggle')?.textContent.includes('(1)')"));
            await page.evaluate("document.querySelector('.skip-settings-toggle').click()");
            await page.show("締切の回");
            assert.equal(await page.evaluate("document.querySelector('.skip-setting button')"), null);
            await page.click("設定");
            await page.click("全て");
            await page.evaluate("document.querySelector('.deviation-sort input').click()");
            await page.click("負荷");
            await expectLoadTab(page, "ρ推移");
            assert.equal(await page.evaluate(rhoSelectedDate), second);
            await page.click("前日");
            await page.click("一覧");
            await until("graph date clears all and restores the sorted daily list", () => page.evaluate(
                `document.querySelector('.date-pill[aria-pressed=true]')?.title === "${first}" &&
                !!document.querySelector('.deviation-heading[aria-sort=descending]') && !document.querySelector('.all-task-table')`));
            await expectTaskSearchFocus(page);
            assert.equal(await value(page, dateField), first.split("-").map(Number).join("/"));
            await page.click(second);
            assert.equal(await page.evaluate("document.querySelector('.date-jump-submit').disabled"), true);
            await page.evaluate("document.querySelector('.date-jump-form').requestSubmit()");
            assert.equal(await page.evaluate("document.querySelector('.date-input-error')"), null);
            await page.click("全て");
            await page.click("完了");
            await until("all to completed selects today", () => page.evaluate(
                `document.querySelector('.completed-list-view .date-pill[aria-pressed=true]')?.title === "${first}"`));
            await fill(page, dateField, outside.replaceAll("-", "/"));
            await page.click("入力した日付を表示");
            await page.click("負荷");
            await page.show("この日のデータは保存されていません");
            assert.equal(await page.evaluate(rhoSelectedDate), outside);
            await page.click("保存初日を表示");
            assert.equal(await page.evaluate(rhoSelectedDate), first);
            await submitRhoDate(page, second);
            await until("graph date field selects the second day", async () => await page.evaluate(rhoSelectedDate) === second);
            await focusControl(page, ".rho-date-controls .date-jump-input");
            await expectTabShortcut(page, "L", "セッション");
            await page.show("自動セッション");
            await expectTabShortcut(page, "H", "負荷");
            await expectLoadTab(page, "ρ推移");
            await expectTabShortcut(page, "H", "一覧");
            await savedSchedule(page);
            await expectTaskSearchFocus(page);
            assert.equal(await value(page, dateField), second.split("-").map(Number).join("/"));
            assert.equal(await dispatchTabShortcut(page, "L", { composing: true }), false);
            assert.equal(await activeTab(page), "一覧");
            await focusControl(page, ".deviation-sort input[type=checkbox]");
            assert.equal(await dispatchTabShortcut(page, "L"), false);
            assert.equal(await activeTab(page), "一覧");
            await focusControl(page, filterField);
            await expectTabShortcut(page, "L", "負荷");
            await expectTabShortcut(page, "H", "一覧");
            await expectTaskSearchFocus(page);
            await fill(page, dateField, outside.replaceAll("-", "/"));
            await page.click("入力した日付を表示");
            await page.show(outside + " この日のデータは保存されていません");
            await page.click("完了");
            await page.show("1月4日の完了");
            assert.equal(page.apiRequestCount(), calls);
        });
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.show("1月4日の完了");
            await expectTaskSearchFocus(page);
            assert.equal(await value(page, dateField), "2025/1/4");
            assert.equal(await value(page, filterField), "検索条件");
            assert.equal(page.apiRequestCount(), 0);
            await server.start();
            await page.setOffline(false);
            await page.sync();
            await until("synced completed report refreshed from server", () => page.evaluate(
                "!document.querySelector('.offline-shell') && !!document.querySelector('.completed-report-summary [class]') && document.querySelector('.completed-report h2')?.textContent === '1月4日の完了'"));
            assert.equal(page.requestCount("/api/web_list_completed_tasks"), 1);
            assert.equal(await value(page, dateField), "2025/1/4");
            assert.equal(await value(page, filterField), "検索条件");
        }, { offlineAtStartup: true });
    } finally {
        try { await server?.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});


for (const [season, startedAt] of [["winter", "2026-12-21T09:00:00+09:00"],
    ["summer", "2026-07-21T09:00:00+09:00"]]) {
test(`Yellowknife selection keeps UTC minus six and survives reload in ${season}`, {
    skip: !(chrome && serverBinary), timeout: 180_000,
}, async () => {
    const work = await mkdtemp(join(tmpdir(), "schronu-timezone-"));
    const profile = join(work, "profile");
    const server = await isolatedServer(work);
    const started = Date.parse(startedAt);
    try {
        await server.start();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await page.click("一覧");
            await page.click("設定");
            await page.click("タイムゾーンを選ぶ…");
            await page.show("イエローナイフ");
            await page.evaluate(`const input = document.querySelector('.display-timezone-settings input[type=search]');
                input.value = 'イエローナイフ'; input.dispatchEvent(new Event('input', { bubbles: true }));`);
            await page.click("イエローナイフ");
            await page.show("一覧の日付は日本時間 · 時刻はイエローナイフ");
            assert.equal(await page.evaluate("localStorage.getItem('schronu_web.display_timezone.v1')"), "Etc/GMT+6");
            await page.click("設定");
            await prepareOffline(page);
        });
        await server.stop();
        await withBrowser(profile, server.url, "Asia/Tokyo", async page => {
            await savedSchedule(page);
            await page.show("一覧の日付は日本時間 · 時刻はイエローナイフ");
            await selectSavedTaskDate(page);
            await page.clock(started);
            await page.click(taskName + ": セッションに追加");
            await page.show("記録して完了");
            await until("UTC minus six session start", () => page.evaluate(
                "document.querySelector('.session-time-range time')?.textContent === '18:00'"));
        }, { offlineAtStartup: true });
    } finally {
        try { await server.stop(); } finally { await rm(work, { recursive: true, force: true, maxRetries: 3 }); }
    }
});
}
