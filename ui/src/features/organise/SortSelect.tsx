import type { Query } from "../../api/bindings/QueryShape";
import { Button, SelectField, Tooltip, type SelectOption } from "../../controls";
import { organiseText as t } from "../../text/organise";
import { useGridStore } from "../grid";
import "./SortSelect.css";

type Sort = Query["sort"];

/** The sorts, read when drawn so they are in the language in use. */
const sorts = (): SelectOption[] => (Object.keys(t.sorts) as Sort[]).map((value) => ({ value, label: t.sorts[value] }));

/** The sorts whose own direction starts at the small end: the arrow points up. */
const RISES: readonly Sort[] = ["date", "name"];

/** Re-runs the query in another order, with the selection kept. */
function change(patch: Partial<Query>): void {
  const state = useGridStore.getState();
  state.setQuery({ ...state.query, ...patch });
}

/**
 * The Sort control (docs/05-organising.md, "Sorting"). It sits beside the
 * view switch while the grid is the view, the way Day / Month sit there
 * for the timeline (owner's feedback, issue 182). The button beside the
 * list says which way the sort runs and turns it round (issue 326); another
 * sort starts in its own direction.
 */
export function SortSelect() {
  const sort = useGridStore((s) => s.query.sort);
  const reversed = useGridStore((s) => s.query.reversed);
  const directions = t.directions[sort];
  return (
    <div className="ow-sort">
      <SelectField
        label={t.bar.sort}
        value={sort}
        options={sorts()}
        onChange={(next) => change({ sort: next as Sort, reversed: false })}
      />
      {directions && (
        <Tooltip text={t.turnTo(directions[reversed ? 0 : 1])}>
          <Button
            icon={RISES.includes(sort) === reversed ? "arrow-down" : "arrow-up"}
            onClick={() => change({ reversed: !reversed })}
          >
            {directions[reversed ? 1 : 0]}
          </Button>
        </Tooltip>
      )}
    </div>
  );
}
