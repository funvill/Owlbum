import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { setApi } from "../../api";
import { createFakeApi } from "../../api/fake";
import { BoxCorrections } from "./BoxCorrections";

it("sends the selected box to remove, then clears the selection", async () => {
  const fake = createFakeApi();
  setApi(fake);
  const box = { id: 4, label: "owl", score: null, x: 0.1, y: 0.2, w: 0.3, h: 0.4 };
  const clear = vi.fn();
  render(<BoxCorrections photo={7} selected={box} editable plan={null} clear={clear}
    view={{ zoom: 1, x: 0, y: 0 }} fitted={{ width: 100, height: 100 }}>{null}</BoxCorrections>);
  await userEvent.click(screen.getByRole("button", { name: "Remove box" }));
  await waitFor(() => expect(clear).toHaveBeenCalledOnce());
  expect(fake.calls.filter((call) => call.command === "photo_object_box")).toEqual([
    { command: "photo_object_box", args: { id: 7, region: box, change: { kind: "remove" } } },
  ]);
});
