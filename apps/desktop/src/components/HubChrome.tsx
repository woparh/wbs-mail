import { useEffect, useState, type ReactNode } from "react";
import { Icon, type IconName } from "../icons";
import { GITHUB_REPO_URL, fetchGithubStars } from "../platform";

/** Gradient page heading ported from WBS Kit's hub shell. */
export function PageHead({
  title,
  sub,
  right,
}: {
  title: ReactNode;
  sub?: ReactNode;
  right?: ReactNode;
}) {
  return (
    <header className="page-head">
      <div className="ph-text">
        <h1>{title}</h1>
        {sub ? <div className="sub">{sub}</div> : null}
      </div>
      {right ? <div className="ph-right">{right}</div> : null}
    </header>
  );
}

/** GitHub star banner shown above every hub page, like in WBS Kit. */
export function StarBanner({ onOpenGithub }: { onOpenGithub: () => void }) {
  const [stars, setStars] = useState<number | null>(null);

  useEffect(() => {
    let alive = true;
    const load = () => {
      void fetchGithubStars().then((count) => {
        if (alive && count !== null) setStars(count);
      });
    };
    load();
    window.addEventListener("online", load);
    return () => {
      alive = false;
      window.removeEventListener("online", load);
    };
  }, []);

  return (
    <div className="gh-star glass">
      <Icon name="github" size={17} className="gh-star-ico" />
      <span className="gh-star-txt">
        Если вам нравится WBS Mail, нам будет приятно, если вы поставите звёздочку на GitHub
      </span>
      <span className={`gh-star-count${stars === null ? " loading" : ""}`}>
        <Icon name="star" size={11} filled />
        {stars !== null ? stars.toLocaleString("ru-RU") : "…"}
      </span>
      <a
        className="gh-star-link"
        href={GITHUB_REPO_URL}
        target="_blank"
        rel="noreferrer"
        onClick={(event) => {
          event.preventDefault();
          onOpenGithub();
        }}
      >
        <Icon name="external-link" size={12} strokeWidth={2.2} />
        Открыть на GitHub
      </a>
    </div>
  );
}

/** Collapsible settings card ported from WBS Kit's SettingGroup. */
export function SetGroup({
  id,
  icon,
  color,
  title,
  sub,
  children,
  focus = false,
  forceOpen,
}: {
  id: string;
  icon: IconName;
  color: string;
  title: string;
  sub?: string;
  children: ReactNode;
  focus?: boolean;
  forceOpen?: boolean;
}) {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (focus) setOpen(true);
  }, [focus]);

  const shown = forceOpen === undefined ? open : forceOpen;

  return (
    <section
      id={id}
      className={`glass set-group${shown ? " open wide" : ""}${forceOpen === false ? " is-hide" : ""}`}
    >
      <button
        type="button"
        className="set-group-head"
        aria-expanded={shown}
        onClick={() => setOpen((value) => !value)}
      >
        <span className="set-group-ico" style={{ color }}>
          <Icon name={icon} size={16} />
        </span>
        <span className="set-group-txt">
          <b>{title}</b>
          {sub ? <small>{sub}</small> : null}
        </span>
        <Icon name="chevron-down" size={16} className="set-group-chev" />
      </button>
      {shown ? <div className="set-group-body">{children}</div> : null}
    </section>
  );
}

/** Accessible WBS Kit switch used in settings rows. */
export function HubToggle({
  on,
  onChange,
  label,
  disabled = false,
}: {
  on: boolean;
  onChange: (next: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      className={`toggle${on ? " on" : ""}`}
      disabled={disabled}
      onClick={() => onChange(!on)}
    />
  );
}
