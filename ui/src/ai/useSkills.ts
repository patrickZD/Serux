import { useCallback, useEffect, useRef, useState } from "react";

import type { AiApi } from "./api";
import type { SkillView } from "./skills";

/**
 * The Skills on disk (T163): read when the panel opens and again when the `/` menu or the model
 * picker opens, so a Skill copied into the directory shows up without a restart. A failed read
 * keeps the list that was there. Only the newest answer counts.
 */
export function useSkills(api: AiApi): { skills: SkillView[]; refresh: () => void } {
  const [skills, setSkills] = useState<SkillView[]>([]);
  const latest = useRef(0);
  const refresh = useCallback(() => {
    const mine = ++latest.current;
    api
      .skills()
      .then((list) => {
        if (mine === latest.current) {
          setSkills(list);
        }
      })
      .catch(() => undefined);
  }, [api]);
  useEffect(() => {
    refresh();
    return () => {
      latest.current += 1;
    };
  }, [refresh]);
  return { skills, refresh };
}
