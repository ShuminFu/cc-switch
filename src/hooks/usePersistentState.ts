import { useCallback, useEffect, useState } from "react";

function readJson<T>(key: string, parse: (raw: unknown) => T): T {
  try {
    const stored = localStorage.getItem(key);
    return parse(stored ? JSON.parse(stored) : null);
  } catch {
    return parse(null);
  }
}

/**
 * 按 key 持久化到 localStorage 的状态（UX-F5 筛选栏等单用户偏好）。
 *
 * - `parse` 负责校验并给出默认值（收到 null 时返回默认值）；
 * - key 变化（例如切换应用）时重新读取该 key 下的值；
 * - 存储不可用（隐私模式、配额满）时只在本次会话内生效。
 */
export function usePersistentState<T>(
  key: string,
  parse: (raw: unknown) => T,
): [T, (next: T | ((prev: T) => T)) => void] {
  const [state, setState] = useState<{ key: string; value: T }>(() => ({
    key,
    value: readJson(key, parse),
  }));

  // key 变了：渲染期间同步切换，避免先用旧 key 的值渲染一帧
  let current = state;
  if (state.key !== key) {
    current = { key, value: readJson(key, parse) };
    setState(current);
  }

  useEffect(() => {
    try {
      localStorage.setItem(current.key, JSON.stringify(current.value));
    } catch {
      // 存储不可用时忽略
    }
  }, [current.key, current.value]);

  const update = useCallback((next: T | ((prev: T) => T)) => {
    setState((prev) => ({
      key: prev.key,
      value:
        typeof next === "function" ? (next as (p: T) => T)(prev.value) : next,
    }));
  }, []);

  return [current.value, update];
}
