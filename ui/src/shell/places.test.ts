import { expect, test, vi } from "vitest";
import { ROUTES } from "@/routes";

test("every place is fetched ahead of time, also when one of them fails", async () => {
  const fetched: string[] = [];
  for (const { id } of ROUTES) {
    vi.doMock(`../workspaces/${id}/index.tsx`, () => {
      fetched.push(id);
      if (id === "market") throw new Error("The connection was lost.");
      return { default: () => null };
    });
  }
  const { fetchPlaces } = await import("./WorkspaceHost");
  await fetchPlaces();
  expect(fetched.toSorted()).toEqual(ROUTES.map((r) => r.id).toSorted());
});
