"""`two players leave bed`: a player who leaves while in bed comes back awake beside it."""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _two_players import FLOOR, arena, leave_arena, tick  # noqa: E402

GROUP = 'two players leave bed'


def cases(cmd, setup):
    """`ServerPlayer.disconnect` ends the sleep before `PlayerList.remove` saves the player: the bed is free at once,
    a straw bed breaks, and the saved player stands beside it. The next login reads that save."""
    foot = (10, FLOOR + 1, 10)
    head = (10, FLOOR + 1, 11)

    def bed(name, part, at, state=''):
        return f'{at[0]} {at[1]} {at[2]} {name}[facing=south,part={part}{state}]'

    ops = [{'op': 'second_join'}, *arena(setup, 33110)]
    for name in ('red_bed', 'straw_bed'):
        ops += setup(f'/setblock {bed(name, "foot", foot)} strict', f'/setblock {bed(name, "head", head)} strict')
        ops += [{'op': 'use_block', 'pos': list(foot), 'player': 'Second'}, tick(3),
                cmd('/data get entity @a[name=Second,limit=1] sleeping_pos'),
                cmd(f'/execute if block {bed(name, "head", head, ",occupied=true")}'),
                {'op': 'second_leave'},
                cmd(f'/execute if block {bed(name, "head", head, ",occupied=false")}'),
                cmd(f'/execute if block {head[0]} {head[1]} {head[2]} air'),
                {'op': 'second_join'}]
        ops += [cmd(f'/data get entity @a[name=Second,limit=1] {key}')
                for key in ('sleeping_pos', 'SleepTimer', 'Pos', 'Rotation')]
        ops += [cmd(f'/execute if block {bed(name, "head", head, ",occupied=true")}'),
                *setup(f'/fill {foot[0]} {foot[1]} {foot[2]} {head[0]} {head[1]} {head[2]} air strict',
                       '/tp Second 10.5 210 8.5'), tick(3)]
    return ops + leave_arena(setup)
