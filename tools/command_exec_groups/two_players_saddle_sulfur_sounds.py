"""`two players saddle sulfur sounds`: where a pig, a strider and a sulfur cube take a saddle or a block, and how a silent one does it unheard."""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _two_players import arena, click, leave_arena, mob_uuid, saved, summon, tick  # noqa: E402

GROUP = 'two players saddle sulfur sounds'

SILENT = ',Silent:1b'
BODY = ',equipment:{body:{id:"minecraft:stone"}}'
SHEARS = '/setblock 7 210 6 dispenser[facing=south]{Items:[{Slot:0b,id:"minecraft:shears"}]}'
STONE = '/setblock 7 210 6 dispenser[facing=south]{Items:[{Slot:0b,id:"minecraft:stone"}]}'
DROP = '/summon item 7.5 210 8.5 {Item:{id:"minecraft:stone"}}'
POWER = '/setblock 7 211 6 redstone_block'
# (kind, summon NBT, the click: an item to hold, 'attack', or the commands that do it, the field it changes)
CASES = [
    ('pig', '', 'saddle', 'equipment'),
    ('strider', '', 'saddle', 'equipment'),
    ('sulfur_cube', ',Age:-2000', 'slime_ball', 'Age'),
    ('sulfur_cube', ',Size:2', 'stone', 'equipment'),
    ('sulfur_cube', ',Size:2' + BODY, 'dirt', 'equipment'),
    ('sulfur_cube', ',Size:2' + BODY, 'shears', 'equipment'),
    ('sulfur_cube', ',Size:2' + BODY, 'attack', 'Health'),
    ('sulfur_cube', ',Size:2', 'bucket', 'Age'),
    ('sulfur_cube', ',Size:2', [DROP], 'equipment'),
    ('sulfur_cube', ',Size:2', [STONE, POWER], 'equipment'),
    ('sulfur_cube', ',Size:2' + BODY, [SHEARS, POWER], 'equipment'),
]
FOOD = {'pig': 'carrot', 'strider': 'warped_fungus', 'sulfur_cube': 'slime_ball'}


def cases(cmd, setup):
    """`LivingEntity.onEquipItem` and `Entity.playSound`: at the feet, on the mob's own slider, nothing from a silent
    mob. Second listens. A saddle's seed comes from the mob's random and a silent mob draws none, which the pitch of
    the meal after it shows. `SulfurCube.playEatingSound` draws its pitch, silent or not."""
    ops = [{'op': 'second_join'}]
    runs = [(kind, nbt + silent, act, field) for kind, nbt, act, field in CASES for silent in ('', SILENT)]
    for seed, (kind, nbt, act, field) in enumerate(runs, 32600):
        ops += arena(setup, seed, player='5.5 210 8.5')
        # `LivingEntity.onEquipItem` is unheard before the mob's first tick.
        ops += [summon(cmd, kind, seed, '7.5 210 8.5', ',NoAI:1b' + nbt), tick(1)]
        ops.append({'op': 'second_sounds', 'label': f'{seed} start', 'filter': '(none, only empties the queue)'})
        if isinstance(act, list):
            # An item can be picked up after 10 ticks at the most, and a dispenser fires after 4.
            ops += setup(*act) + [tick(12)]
        elif act == 'attack':
            ops += setup('/item replace entity Player weapon.mainhand with air') + [click('Player', seed), tick(1)]
        else:
            ops += setup(f'/item replace entity Player weapon.mainhand with {act} 1')
            ops.append(click('Player', seed, 'interact'))
        ops.append(saved(cmd, seed, field))
        if kind != 'sulfur_cube' or 'Age' in nbt:
            ops += setup(f'/data merge entity {mob_uuid(seed)} {{Silent:0b}}',
                         f'/item replace entity Player weapon.mainhand with {FOOD[kind]} 1')
            ops += [click('Player', seed, 'interact'), saved(cmd, seed, 'Silent')]
        # Horizon sends a player's sounds at the end of the tick.
        ops += [tick(1), {'op': 'second_sounds', 'label': f'{seed} {kind}{nbt} {act}', 'filter': kind, 'detail': True}]
        ops += setup(f'/kill {mob_uuid(seed)}')
    return ops + leave_arena(setup)
