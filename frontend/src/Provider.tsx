import { IconCheck, IconFlameFilled, IconCircleDashed } from '@tabler/icons-react';
import { createContext, useContext } from 'react';

export const Sources = createContext({ cf: true, mr: true, modrinth: false, choose: (_mr: boolean) => {} });
export function useSource() {
  const { modrinth } = useContext(Sources);
  return { modrinth, name: modrinth ? 'Modrinth' : 'CurseForge', url: modrinth ? '/modrinth' : '/catalog' };
}
export function ProviderSwitch({
  counts,
  reset,
  locked = false,
}: {
  counts?: number[];
  reset?: () => void;
  locked?: boolean;
}) {
  const { cf, mr, modrinth, choose } = useContext(Sources);
  return (
    <div className='cf-source' role='group' aria-label='Download source'>
      {['CurseForge', 'Modrinth'].map((label, i) => {
        const active = modrinth === !!i;
        if (!(i ? mr : cf)) return null;
        const Icon = i ? IconCircleDashed : IconFlameFilled;
        return (
          <button
            key={label}
            data-source={label}
            type='button'
            aria-pressed={active}
            disabled={locked && !active}
            onClick={() => {
              if (!active) {
                reset?.();
                choose(!!i);
              }
            }}
          >
            <Icon size={19} stroke={2.5} />
            {label}
            {counts && <span>{counts[i]}</span>}
            {active && <IconCheck size={16} stroke={3} />}
          </button>
        );
      })}
    </div>
  );
}
