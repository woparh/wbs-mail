import { useEffect, useRef, useState, type CSSProperties } from "react";
import { Icon } from "../icons";
import {
  WBSGLASS_SLIDERS,
  wbsGlassChanged,
  normalizeWbsGlass,
  type WbsGlassBool,
} from "../wbsglass";
import type { WbsGlassPrefs } from "../types";
import { HubToggle } from "./HubChrome";

interface WbsGlassSettingsProps {
  value: WbsGlassPrefs;
  /** Applies the glass to the page immediately while a slider is dragged. */
  onPreview: (next: WbsGlassPrefs) => void;
  /** Persists the finished change (pointer/key release, blur, switch flip, reset). */
  onCommit: (next: WbsGlassPrefs) => void;
}

const SLIDER_TEXT: Record<(typeof WBSGLASS_SLIDERS)[number], { title: string; desc: string }> = {
  frost: {
    title: "Матовость",
    desc: "Насколько размыто изображение за стеклом. В самом левом положении стекло прозрачное.",
  },
  tint: {
    title: "Оттенок",
    desc: "Насколько сильно тон палитры перекрывает изображение и затемняет его.",
  },
  refract: {
    title: "Преломление на краях",
    desc: "Насколько широкой и заметной будет преломляющая кромка стекла.",
  },
  sat: {
    title: "Насыщенность цвета",
    desc: "Насколько насыщены цвета за стеклом.",
  },
  surface: {
    title: "Заливка поверхности",
    desc: "Насколько сильно панели приложения перекрывают стекло. В крайнем левом положении перекрытия нет, и текст может плохо читаться.",
  },
};

/**
 * «Параметры WBSGlass» in Settings → «Оформление», ported from WBS Kit.
 * Sliders apply the glass immediately; values are persisted on release/blur so dragging does not
 * write ui-prefs.json on every pixel. The switch, «flat» and «freeze» save at once.
 */
export function WbsGlassSettings({ value, onPreview, onCommit }: WbsGlassSettingsProps) {
  const [local, setLocal] = useState<WbsGlassPrefs>(() => normalizeWbsGlass(value));
  const localRef = useRef(local);
  localRef.current = local;
  const dirtyRef = useRef(false);
  const sig = JSON.stringify(normalizeWbsGlass(value));

  useEffect(() => {
    const next = normalizeWbsGlass(value);
    localRef.current = next;
    dirtyRef.current = false;
    setLocal(next);
    // `sig` is the serialized `value`: re-sync only when the stored parameters really change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sig]);

  const preview = (next: WbsGlassPrefs) => {
    localRef.current = next;
    dirtyRef.current = true;
    setLocal(next);
    onPreview(next);
  };

  const commit = () => {
    if (!dirtyRef.current) return;
    dirtyRef.current = false;
    onCommit(localRef.current);
  };

  const flip = (key: WbsGlassBool) => {
    const next = { ...localRef.current, [key]: !localRef.current[key] };
    localRef.current = next;
    dirtyRef.current = false;
    setLocal(next);
    onCommit(next);
  };

  const reset = () => {
    const next = normalizeWbsGlass({});
    next.on = localRef.current.on;
    localRef.current = next;
    dirtyRef.current = false;
    setLocal(next);
    onCommit(next);
  };

  const changed = wbsGlassChanged(local);

  return (
    <div className={`set-col set-full wbsg-panel${local.on ? " is-on" : ""}`}>
      <div className="wbsg-head">
        <div className="wbsg-head__txt">
          <b>
            <Icon name="sparkles" size={14} /> Параметры WBSGlass
          </b>
          <small>Стекло и прозрачность панелей WBS Mail</small>
        </div>
        <div className="wbsg-head__ctl">
          <span className={`wbsg-badge${changed === 0 ? " is-zero" : ""}`} aria-live="off">
            Изменено: {changed}
          </span>
          <HubToggle
            on={local.on}
            onChange={() => flip("on")}
            label="Стекло WBSGlass"
          />
        </div>
      </div>
      <div className="wbsg-onrow">
        <span>
          Режим стекла по мотивам RustyFiles: матовость, оттенок, преломление, насыщенность и
          заливка. Включённый WBSGlass делает окно прозрачным: за панелями виден рабочий стол, а
          текст и кнопки остаются чёткими. Палитра и шрифт ANS — из темы WBS Mail.
        </span>
        <button
          type="button"
          className="btn sm wbsg-reset"
          disabled={changed === 0}
          onClick={reset}
        >
          Сбросить до значений по умолчанию
        </button>
      </div>
      <div className="wbsg-body">
        {WBSGLASS_SLIDERS.map((key) => {
          const text = SLIDER_TEXT[key];
          return (
            <div className="wbsg-row" key={key}>
              <div className="wbsg-row__txt">
                <b>{text.title}</b>
                <small>{text.desc}</small>
              </div>
              <div className="wbsg-ctl">
                <input
                  type="range"
                  className="wbsg-range"
                  min="0"
                  max="100"
                  step="1"
                  value={local[key]}
                  style={{ "--v": local[key] } as CSSProperties}
                  aria-label={text.title}
                  aria-valuetext={`${local[key]} / 100`}
                  onChange={(event) =>
                    preview({ ...localRef.current, [key]: Number(event.target.value) })
                  }
                  onPointerUp={commit}
                  onKeyUp={commit}
                  onBlur={commit}
                />
                <output className="wbsg-val">{local[key]}</output>
              </div>
            </div>
          );
        })}
        <div className="wbsg-trow">
          <div className="wbsg-row__txt">
            <b>Отключать преломление по краям в развёрнутых окнах</b>
            <small>В развёрнутом окне кромка-преломление скрывается.</small>
          </div>
          <HubToggle
            on={local.flat}
            onChange={() => flip("flat")}
            label="Отключать преломление по краям в развёрнутых окнах"
          />
        </div>
        <div className="wbsg-trow">
          <div className="wbsg-row__txt">
            <b>Не обновлять стекло, пока окно не на переднем плане</b>
            <small>Пока окно не в фокусе, аврора, снег и блик фона ставятся на паузу.</small>
          </div>
          <HubToggle
            on={local.freeze}
            onChange={() => flip("freeze")}
            label="Не обновлять стекло, пока окно не на переднем плане"
          />
        </div>
      </div>
      <div className="hint wbsg-hint">
        Рецепт WBSGlass применяется к панелям .glass поверх текущей палитры и шрифта ANS; когда
        режим выключен, интерфейс выглядит как раньше.
      </div>
    </div>
  );
}
