import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../src/App";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function jsonResponse(value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

describe("SkillsPage request selection", () => {
  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    document.body.innerHTML = "";
  });

  it("ignores body and tool graph responses from a superseded skill selection", async () => {
    const bodies = new Map([
      ["skill-a", deferred<Response>()],
      ["skill-b", deferred<Response>()],
    ]);
    const graphs = new Map([
      ["skill-a", deferred<Response>()],
      ["skill-b", deferred<Response>()],
    ]);
    const fetchMock = vi.fn((input: RequestInfo | URL) => {
      const url = new URL(String(input), window.location.origin);
      if (url.pathname === "/api/skills") {
        return Promise.resolve(
          jsonResponse({
            available: true,
            total: 2,
            returned: 2,
            items: [
              {
                skill_id: "skill-a",
                name: "Skill A",
                roles: [],
                enabled: true,
                version: "1",
              },
              {
                skill_id: "skill-b",
                name: "Skill B",
                roles: [],
                enabled: true,
                version: "1",
              },
            ],
          }),
        );
      }
      if (url.pathname.endsWith("/body")) {
        return bodies.get(url.pathname.split("/")[3]!)!.promise;
      }
      if (url.pathname === "/api/skills/graph") {
        return graphs.get(url.searchParams.get("skill")!)!.promise;
      }
      return Promise.resolve(jsonResponse({}));
    });
    vi.stubGlobal("fetch", fetchMock);
    window.history.pushState({}, "", "/skills");
    render(<App />);

    fireEvent.click(await screen.findByTestId("skill-row-skill-a"));
    fireEvent.click(screen.getByTestId("skill-row-skill-b"));

    bodies.get("skill-b")!.resolve(
      jsonResponse({
        available: true,
        skill_id: "skill-b",
        name: "Skill B",
        body: "body B",
        size_bytes: 6,
        content_sha256: "b".repeat(64),
        source_ref: null,
      }),
    );
    graphs.get("skill-b")!.resolve(
      jsonResponse({
        available: true,
        limit: 200,
        count: 1,
        skill_count: 1,
        items: [],
        skills: [{ skill: "skill-b", tools: ["tool:tool-b"], tool_count: 1 }],
      }),
    );
    expect(await screen.findByText("body B")).toBeTruthy();
    expect(await screen.findByText("tool-b")).toBeTruthy();

    bodies.get("skill-a")!.resolve(
      jsonResponse({
        available: true,
        skill_id: "skill-a",
        name: "Skill A",
        body: "body A",
        size_bytes: 6,
        content_sha256: "a".repeat(64),
        source_ref: null,
      }),
    );
    graphs.get("skill-a")!.resolve(
      jsonResponse({
        available: true,
        limit: 200,
        count: 1,
        skill_count: 1,
        items: [],
        skills: [{ skill: "skill-a", tools: ["tool:tool-a"], tool_count: 1 }],
      }),
    );

    await waitFor(() => {
      expect(screen.getByTestId("skill-body-panel").textContent).toContain("body B");
      expect(screen.getByTestId("skill-tools-panel").textContent).toContain("tool-b");
    });
    expect(screen.queryByText("body A")).toBeNull();
    expect(screen.queryByText("tool-a")).toBeNull();
  });
});
