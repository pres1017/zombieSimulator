"""Configuration: defaults.yaml merged with an optional county/run config."""
from __future__ import annotations

import copy
from pathlib import Path
from typing import Any

import yaml

DEFAULTS_PATH = Path(__file__).with_name("defaults.yaml")


class Cfg(dict):
    """A dict whose keys can also be read as attributes (cfg.run.seed)."""

    def __getattr__(self, key: str) -> Any:
        try:
            return self[key]
        except KeyError as exc:
            raise AttributeError(key) from exc

    def __setattr__(self, key: str, value: Any) -> None:
        self[key] = value

    @staticmethod
    def wrap(obj: Any) -> Any:
        if isinstance(obj, dict):
            return Cfg({k: Cfg.wrap(v) for k, v in obj.items()})
        if isinstance(obj, list):
            return [Cfg.wrap(v) for v in obj]
        return obj

    def to_plain(self) -> dict:
        def unwrap(o: Any) -> Any:
            if isinstance(o, dict):
                return {k: unwrap(v) for k, v in o.items()}
            if isinstance(o, list):
                return [unwrap(v) for v in o]
            return o

        return unwrap(self)


def deep_merge(base: dict, override: dict) -> dict:
    out = copy.deepcopy(base)
    for k, v in override.items():
        if isinstance(v, dict) and isinstance(out.get(k), dict):
            out[k] = deep_merge(out[k], v)
        else:
            out[k] = copy.deepcopy(v)
    return out


def set_dotted(d: dict, dotted: str, value: Any) -> None:
    parts = dotted.split(".")
    cur = d
    for p in parts[:-1]:
        cur = cur.setdefault(p, {})
    cur[parts[-1]] = value


def set_override(cfg: dict, item: str) -> None:
    """Apply one 'section.key=value' override to a loaded config, in place."""
    key, _, raw = item.partition("=")
    set_dotted(cfg, key.strip(), Cfg.wrap(yaml.safe_load(raw)))


def load_config(path: str | Path | None = None, overrides: list[str] | None = None) -> Cfg:
    with open(DEFAULTS_PATH, encoding="utf-8") as f:
        data = yaml.safe_load(f)
    if path:
        with open(path, encoding="utf-8") as f:
            data = deep_merge(data, yaml.safe_load(f) or {})
    for item in overrides or []:
        key, _, raw = item.partition("=")
        set_dotted(data, key.strip(), yaml.safe_load(raw))
    return Cfg.wrap(data)
