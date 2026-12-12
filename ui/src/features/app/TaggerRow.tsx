import { useEffect, useId, useRef, useState } from "react";
import type { HfModel } from "../../api/bindings/HfModel";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { Tagger } from "../../api/bindings/Tagger";
import type { TaggerList } from "../../api/bindings/TaggerList";
import { Button, Dialog, MenuButton, TextField, type MenuEntry } from "../../controls";
import { Icon } from "../../icons";
import { taggingSettingsText as t } from "../../text/app";
import { AddTagger } from "./AddTagger";
import { measuredSeconds } from "./jobs";
import { LicenceNote } from "./LicenceNote";
import { ModelTest } from "./ModelTest";
import { ProgramTest } from "./ProgramTest";
import { ConfirmStrip, ModelActions } from "./TaggingModels";
import { modelSize, modelSpeed, programLine, renamed } from "./taggers";

interface TaggerRowProps {
  tagger: Tagger;
  index: number;
  state: ModelsState;
  onAsk: (m: ModelInfo) => void;
  onCancelDownload: () => void;
  /** Its model waits for another download; how to take it out of the queue. */
  onUnqueue: (() => void) | undefined;
  /** Change model…: the models that do this tagger's job; none for a Local program. */
  onChangeModel: (() => void) | undefined;
  onPause: (paused: boolean) => void;
  /** Saves a new name; resolves to the refusal's message, or null when saved. */
  onRename: (name: string) => Promise<string | null>;
  onMove: (to: number) => void;
  onRemove: () => void;
  /** Edit…: adds a model found on Hugging Face, as Add tagger… does. */
  onAddModel: (m: HfModel) => Promise<ModelInfo | null>;
  /** Edit… saved the tagger: the list as Owlbum saved it. */
  onEdited: (list: TaggerList) => void;
}

/**
 * One job that is set up, a tagger of the list: its name and model, the
 * model's size, speed and licence, its install state with Download and
 * progress, a Pause switch and a menu with Rename, Change model…, Edit…, Move
 * up, Move down and Remove (issue 284, issue 294, issue 329).
 */
export function TaggerRow({
  tagger,
  index,
  state,
  onAsk,
  onCancelDownload,
  onUnqueue,
  onChangeModel,
  onPause,
  onRename,
  onMove,
  onRemove,
  onAddModel,
  onEdited,
}: TaggerRowProps) {
  const id = useId();
  const [renaming, setRenaming] = useState<string | null>(null);
  const [renameError, setRenameError] = useState<string | undefined>(undefined);
  const [removing, setRemoving] = useState(false);
  const [changing, setChanging] = useState(false);
  const renameForm = useRef<HTMLFormElement>(null);
  const item = useRef<HTMLLIElement>(null);
  /** Set when renaming, Edit… or the Remove strip ends without the row going: its menu button gets the focus back. */
  const back = useRef(false);
  const editing = renaming !== null;
  useEffect(() => {
    if (!editing) return;
    const input = renameForm.current?.querySelector("input");
    input?.focus();
    input?.select();
  }, [editing]);
  useEffect(() => {
    if (!back.current || editing || removing || changing) return;
    back.current = false;
    item.current?.querySelector<HTMLElement>("[aria-haspopup=menu]")?.focus();
  });
  const stopRenaming = () => {
    back.current = true;
    setRenaming(null);
  };
  const model = state.models.find((m) => m.id === tagger.model_id);
  const seconds = model === undefined ? null : measuredSeconds(model);
  const local = tagger.method === "local_program";
  const count = state.taggers.taggers.length;
  const notWorking = state.not_working.includes(tagger.id);

  const save = async () => {
    if (renaming === null) return;
    const name = renaming.trim();
    if (name === tagger.name) {
      stopRenaming();
      return;
    }
    const refused = await onRename(name);
    if (refused === null) {
      stopRenaming();
      setRenameError(undefined);
    } else setRenameError(refused);
  };

  const entries: MenuEntry[] = [
    {
      id: "rename",
      label: t.rename,
      onSelect: () => {
        setRenameError(undefined);
        setRenaming(tagger.name);
      },
    },
    ...(onChangeModel === undefined ? [] : [{ id: "model", label: t.jobs.changeMenu, onSelect: onChangeModel }]),
    {
      id: "edit",
      label: t.edit,
      onSelect: () => {
        setRemoving(false);
        setChanging(true);
      },
    },
    {
      id: "up",
      label: t.moveUp,
      ...(index === 0 ? { disabledReason: t.alreadyFirst } : {}),
      onSelect: () => onMove(index - 1),
    },
    {
      id: "down",
      label: t.moveDown,
      ...(index === count - 1 ? { disabledReason: t.alreadyLast } : {}),
      onSelect: () => onMove(index + 1),
    },
    "separator",
    {
      id: "remove",
      label: t.removeTagger,
      danger: true,
      onSelect: () => {
        setChanging(false);
        setRemoving(true);
      },
    },
  ];

  const status = [
    tagger.paused ? t.paused : null,
    notWorking ? t.notWorking : null,
  ].filter((s): s is string => s !== null);

  return (
    <li ref={item} data-tagger={tagger.id} className="ow-tagger ow-jobs__card" aria-labelledby={`${id}-name`}>
      <div className="ow-tagging-settings__row">
        <div className="ow-check__text ow-tagger__text">
          {renaming === null ? (
            <span className="ow-check__label">
              <strong id={`${id}-name`}>{tagger.name}</strong>
              {status.length > 0 && <span className="ow-tagger__status"> · {status.join(" · ")}</span>}
            </span>
          ) : (
            <form
              ref={renameForm}
              id={`${id}-name`}
              aria-label={t.renameLabel(tagger.name)}
              className="ow-tagger__rename"
              onSubmit={(e) => {
                e.preventDefault();
                void save();
              }}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.stopPropagation();
                  stopRenaming();
                }
              }}
            >
              <TextField
                label={t.renameLabel(tagger.name)}
                hideLabel
                value={renaming}
                maxLength={60}
                onChange={setRenaming}
                {...(renameError !== undefined ? { error: renameError } : {})}
              />
              <Button size="sm" type="submit">
                {t.save}
              </Button>
              <Button size="sm" onClick={stopRenaming}>
                {t.cancel}
              </Button>
            </form>
          )}
          <span className="ow-check__description">
            {local
              ? t.taggerLine(t.methods[tagger.method], programLine(tagger.options.program))
              : model === undefined
                ? (tagger.model_id ?? t.noModel)
                : model.label}
          </span>
          {model !== undefined && (
            <span className="ow-check__description">
              <span>{t.jobs.size(modelSize(model.bytes))}</span>
              {" · "}
              <span>{seconds === null ? t.jobs.notMeasured : modelSpeed(seconds)}</span>
              {" · "}
              <LicenceNote licence={model.licence} repo={model.repo} />
            </span>
          )}
          {model === undefined && tagger.model_id !== null && <span className="ow-check__description">{t.modelGone}</span>}
          {model !== undefined && model.state !== "ok" && state.downloading?.model !== model.id && (
            <span className="ow-check__description">{onUnqueue === undefined ? t.waiting : t.jobs.queued}</span>
          )}
        </div>
        <div className="ow-tagging-settings__actions">
          {model !== undefined && onUnqueue !== undefined && state.downloading?.model !== model.id && (
            <Button size="sm" aria-label={t.jobs.queuedCancel(model.label)} onClick={onUnqueue}>
              {t.cancel}
            </Button>
          )}
          {model !== undefined && (onUnqueue === undefined || state.downloading?.model === model.id) && (
            <ModelActions
              model={model}
              state={state}
              notWorking={notWorking}
              removable={false}
              onAsk={() => onAsk(model)}
              onCancel={onCancelDownload}
            />
          )}
          <PauseSwitch name={tagger.name} paused={tagger.paused} onChange={onPause} />
          <MenuButton label={t.menu(tagger.name)} icon="more" entries={entries} />
        </div>
      </div>
      {!local && !changing && <ModelTest tagger={tagger.id} name={tagger.name}
        unavailable={tagger.paused || model?.state !== "ok" || state.not_working.includes(tagger.id) ? t.modelTest.unavailable : null} />}
      {local && !changing && <ProgramTest draft={() => renamed(tagger, tagger.name)} label={t.program.testLabel(tagger.name)} />}
      {changing && (
        <Dialog open title={t.editTitle(tagger.name)} size="wide" dirty onClose={() => setChanging(false)}>
          <AddTagger
            state={state}
            editing={tagger}
            onAddModel={onAddModel}
            onAdded={(list) => {
              back.current = true;
              setChanging(false);
              onEdited(list);
            }}
            onClose={() => {
              back.current = true;
              setChanging(false);
            }}
          />
        </Dialog>
      )}
      {removing && (
        <ConfirmStrip
          question={t.confirmRemoveTagger(tagger.name)}
          confirm={t.removeTagger}
          danger
          onCancel={() => {
            back.current = true;
            setRemoving(false);
          }}
          onConfirm={() => {
            setRemoving(false);
            onRemove();
          }}
        />
      )}
    </li>
  );
}

interface PauseSwitchProps {
  name: string;
  paused: boolean;
  onChange: (paused: boolean) => void;
}

/** "Pause", a switch named for its tagger: on means the tagger is paused. */
function PauseSwitch({ name, paused, onChange }: PauseSwitchProps) {
  return (
    <label className="ow-check ow-tagger__pause">
      <span className="ow-check__box">
        <input
          type="checkbox"
          role="switch"
          className="ow-check__input"
          checked={paused}
          aria-label={t.pauseLabel(name)}
          onChange={(e) => onChange(e.target.checked)}
        />
        <Icon name="check" size="sm" className="ow-check__mark" />
      </span>
      <span className="ow-check__text">
        <span className="ow-check__label" aria-hidden="true">
          {t.pause}
        </span>
      </span>
    </label>
  );
}
