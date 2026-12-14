import { beforeEach, expect, it } from "vitest";
import { setApi } from "../../api";
import { createFakeApi } from "../../api/fake";
import { stageGroups, toggleBoxes, useBoxOverlay } from "./boxState";

beforeEach(() => {
  setApi(createFakeApi());
  useBoxOverlay.setState({ visible: true, hidden: ["objects"] });
});

it("acts on the viewer's photo, and on the preview's again when it closes (issue 358)", () => {
  const preview = stageGroups(["objects"]);
  const viewer = stageGroups(["species"]);
  toggleBoxes();
  expect(useBoxOverlay.getState()).toMatchObject({ visible: false, hidden: ["objects"] });
  viewer();
  // Every eye of the preview's photo is off: B turns them on.
  toggleBoxes();
  expect(useBoxOverlay.getState()).toMatchObject({ visible: true, hidden: [] });
  preview();
});
