import { describe, expect, it } from "vitest";
import { useState } from "react";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Tabs } from "./Tabs";
import { seriousFindings } from "../test/axe";

const TABS = [
  { value: "one", label: "One" },
  { value: "two", label: "Two" },
  { value: "three", label: "Three" },
];

function Harness({ start = "one" }: { start?: string }) {
  const [value, setValue] = useState(start);
  return (
    <>
      <button type="button">Before</button>
      <Tabs label="Parts" tabs={TABS} value={value} onChange={setValue}>
        <button type="button">Inside {value}</button>
      </Tabs>
    </>
  );
}

describe("Tabs", () => {
  it("shows the chosen tab's panel, labelled by its tab, and passes the accessibility check", async () => {
    const { container } = render(<Harness start="two" />);
    const list = screen.getByRole("tablist", { name: "Parts" });
    expect(list).toHaveAttribute("aria-orientation", "vertical");
    const two = screen.getByRole("tab", { name: "Two" });
    expect(two).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tab", { name: "One" })).toHaveAttribute("aria-selected", "false");
    const panel = screen.getByRole("tabpanel", { name: "Two" });
    expect(two).toHaveAttribute("aria-controls", panel.id);
    expect(panel).toHaveTextContent("Inside two");
    expect(await seriousFindings(container)).toEqual([]);
  });

  it("is one Tab stop: only the chosen tab is in the Tab order", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole("button", { name: "Before" }));
    await user.tab();
    expect(screen.getByRole("tab", { name: "One" })).toHaveFocus();
    await user.tab();
    expect(screen.getByRole("button", { name: "Inside one" })).toHaveFocus();
  });

  it("moves and chooses with the arrow keys, Home and End, wrapping at the ends", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole("tab", { name: "One" }));
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("tab", { name: "Two" })).toHaveFocus();
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Inside two");
    await user.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Three" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("tab", { name: "One" })).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    expect(screen.getByRole("tab", { name: "Three" })).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{Home}");
    expect(screen.getByRole("tab", { name: "One" })).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Two" })).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(screen.getByRole("tab", { name: "One" })).toHaveFocus();
  });

  it("chooses a tab on a click", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole("tab", { name: "Three" }));
    expect(screen.getByRole("tabpanel", { name: "Three" })).toHaveTextContent("Inside three");
  });
});
