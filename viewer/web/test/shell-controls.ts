import { expect, type Page } from "@playwright/test";

type WorkerMatch = {
  kind?: string;
  actions?: string[];
  scope?: string;
  flow?: string;
};

export async function controlWorker(page: Page) {
  await page.addInitScript(() => {
    const NativeWorker = window.Worker;
    let match: WorkerMatch | undefined;
    const deferred: ((reject: boolean) => void)[] = [];
    const sent: (string | undefined)[] = [];
    Reflect.set(window, "workerControl", {
      hold(value: WorkerMatch) {
        match = value;
      },
      count: () => deferred.length,
      flows: () => sent.filter((flow) => flow !== undefined),
      release(reject: boolean) {
        match = undefined;
        for (const deliver of deferred.splice(0)) deliver(reject);
      },
    });
    window.Worker = class extends NativeWorker {
      override postMessage(
        message: {
          id?: number;
          kind?: string;
          input?: { flow?: string };
          query?: { action?: { kind?: string }; scope?: { kind?: string } };
          request?: { scope?: { kind?: string } };
        },
        options?: StructuredSerializeOptions,
      ) {
        const flow = message.input?.flow;
        if (flow) sent.push(flow);
        const action = message.query?.action?.kind;
        const scope =
          message.query?.scope?.kind ?? message.request?.scope?.kind;
        const send = () => super.postMessage(message, options);
        if (
          match &&
          (!match.kind || match.kind === message.kind) &&
          (!match.actions || (action && match.actions.includes(action))) &&
          (!match.scope || match.scope === scope) &&
          (!match.flow || match.flow === flow)
        ) {
          deferred.push((reject) => {
            if (!reject) send();
            else {
              this.dispatchEvent(
                new MessageEvent("message", {
                  data: {
                    id: message.id,
                    kind:
                      message.kind === "comparePairedMap"
                        ? "compareError"
                        : "error",
                    problem: {
                      kind: "worker",
                      message: { label: "requestFailed" },
                    },
                  },
                }),
              );
            }
          });
        } else send();
      }
    };
  });
  return {
    hold: (match: WorkerMatch) =>
      page.evaluate(
        (criteria) => Reflect.get(window, "workerControl").hold(criteria),
        match,
      ),
    count: (): Promise<number> =>
      page.evaluate(() => Reflect.get(window, "workerControl").count()),
    flows: (): Promise<string[]> =>
      page.evaluate(() => Reflect.get(window, "workerControl").flows()),
    release: (reject = false) =>
      page.evaluate(
        (reason) => Reflect.get(window, "workerControl").release(reason),
        reject,
      ),
  };
}

export async function openSnapshotUrl(page: Page, url: string) {
  const direct = page.getByRole("button", {
    name: /^(Open snapshot URL|주소로 열기)$/,
  });
  if (!(await page.getByRole("dialog").isVisible())) {
    if (await direct.isVisible()) {
      await direct.click();
    } else {
      await page.keyboard.press("Control+k");
      await page
        .getByRole("option", { name: /^(Open snapshot URL|주소로 열기)$/ })
        .click();
    }
  }
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox").fill(url);
  await dialog.getByRole("button", { name: /^(Open|열기)$/ }).click();
}

export async function openComparison(page: Page) {
  await page.locator(".shell-command-button").click();
  await page
    .getByRole("option", {
      name: /^(Choose snapshots to compare|비교할 스냅샷 고르기)$/,
    })
    .click();
}

export async function chooseSetting(page: Page, name: string | RegExp) {
  await page.keyboard.press("Control+,");
  const settings = page.locator(".shell-modal-settings");
  await settings.getByText(name, { exact: typeof name === "string" }).click();
  await settings
    .locator(".shell-modal-footer")
    .getByRole("button", { name: /^(Close|닫기)$/ })
    .click();
}

export function chooseLanguage(page: Page, language: string) {
  const label =
    language === "en"
      ? "English"
      : language === "ko"
        ? "한국어"
        : /^(Use browser language|브라우저 설정 따르기)$/;
  return chooseSetting(page, label);
}

export function chooseDirection(page: Page, direction: string) {
  return chooseSetting(
    page,
    direction === "right"
      ? /^(Left to right|왼쪽에서 오른쪽으로)$/
      : /^(Top to bottom|위에서 아래로)$/,
  );
}

export function openWholeSnapshotGaps(page: Page) {
  return page.locator(".shell-gap-total").click();
}

export async function openGapKind(page: Page, kind: string) {
  const button = page.locator(".map-gap-kind").filter({
    has: page.getByText(kind, { exact: true }),
  });
  await expect(button).toBeVisible();
  if ((await button.getAttribute("aria-expanded")) === "false")
    await button.click();
  await expect(button).toHaveAttribute("aria-expanded", "true");
  return button;
}

export async function showSummary(page: Page) {
  await expect(page.locator(".shell-project-name")).toBeVisible();
  const summary = page
    .locator(".shell-rail")
    .getByRole("button", { name: /^(Summary|요약)$/ });
  if ((await summary.getAttribute("aria-current")) !== "page")
    await summary.click();
  await expect(page.locator(".summary-tile")).toHaveCount(4);
}

export async function searchDefinition(page: Page, name: string) {
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await page.keyboard.press("Control+k");
  const box = page.locator(".shell-modal-command").getByRole("textbox");
  await box.fill(name);
  await page
    .locator(".shell-modal-command")
    .getByRole("option")
    .filter({ has: page.getByText(name, { exact: true }) })
    .first()
    .click();
}

export async function showOpenProblem(page: Page) {
  const details = page.getByRole("button", {
    name: /^(Show technical details|자세한 오류 보기)$/,
  });
  await expect(details).toBeVisible();
  if ((await details.getAttribute("aria-expanded")) !== "true")
    await details.click();
}

type Point = { x: number; y: number };

export async function observeCard(page: Page, name: string) {
  await page.evaluate(async (label) => {
    const resource = performance
      .getEntriesByType("resource")
      .find((entry) => /\/gosanja_map-[^/]+\.js$/.test(entry.name));
    if (!resource) throw new Error("Map binding did not load");
    const { CompoundMapScene } = (await import(
      resource.name
    )) as typeof import("../bindings/gosanja_map.js");
    const prototype = CompoundMapScene.prototype;
    const pack = prototype.take_packed;
    const state = prototype.view_state;
    const points = new WeakMap<object, [number, number]>();
    prototype.take_packed = function () {
      const geometry = pack.call(this);
      if (geometry) {
        const index =
          geometry.text.findIndex(
            (text, index) => index % 3 === 0 && text === label,
          ) / 3;
        if (index >= 0) {
          const [x, y, width, height] = geometry.boxes.slice(
            index * 4,
            index * 4 + 4,
          );
          points.set(this, [x + width / 2, y + height / 2]);
        }
      }
      return geometry;
    };
    prototype.view_state = function () {
      const view = state.call(this);
      const point = points.get(this);
      const rect = document
        .querySelector(".compound-map-surface > canvas")
        ?.getBoundingClientRect();
      if (point && rect)
        Reflect.set(window, "observedCard", {
          x: rect.left + view.x + point[0] * view.zoom,
          y: rect.top + view.y + point[1] * view.zoom,
        });
      return view;
    };
  }, name);
  await page
    .getByRole("button", { name: "Left to right", exact: true })
    .click();
  await page.waitForFunction(() => Reflect.has(window, "observedCard"));
}

export const cardPoint = (page: Page): Promise<Point> =>
  page.evaluate(() => Reflect.get(window, "observedCard"));
