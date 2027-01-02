"""`items of a player's direct hit`: the explosion of a fireball or wither skull destroys what the player it killed dropped."""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _two_players import FLOOR, arena, leave_arena, mob_uuid, tick, uuid_tag  # noqa: E402

GROUP = "items of a player's direct hit"

ITEMS = ('dirt', 'stone', 'diamond', 'apple')
OWNER = 33150
GHAST = 'Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'
# Name, shot, its saved fields, the victim's maximum health.
SHOTS = [
    ('fireball', 'fireball', 'Motion:[1.5d,0d,0d]', 1),
    ('skull', 'wither_skull', 'Motion:[1.5d,0d,0d]', 1),
    ('blue skull', 'wither_skull', 'dangerous:1b,Motion:[1.5d,0d,0d]', 1),
    ('fireball of a cow', 'fireball', f'Owner:{uuid_tag(OWNER)},Motion:[1.5d,0d,0d]', 1),
    ('skull of a cow', 'wither_skull', f'Owner:{uuid_tag(OWNER)},Motion:[1.5d,0d,0d]', 1),
    # It reaches the ghast too, which dies of a fireball that a player sent back (`Ghast.isReflectedFireball`).
    ('fireball sent back by a player', 'fireball', 'ExplosionPower:3b,Motion:[1.5d,0d,0d]', 1),
    ('skull sent back by a player', 'wither_skull', 'Motion:[1.5d,0d,0d]', 1),
    # The direct hit leaves the player alive and the explosion, at the feet, kills: these items drop after it.
    ('fireball that kills by its explosion', 'fireball', 'ExplosionPower:3b,Motion:[1.5d,0d,0d]', 7),
    ('skull that kills by its explosion', 'wither_skull', 'Motion:[1.5d,0d,0d]', 5.5),
    ('player who lives', 'fireball', 'Motion:[1.5d,0d,0d]', 100),
    # No explosion, and no direct hit.
    ('small fireball', 'small_fireball', 'Motion:[1.5d,0d,0d]', 1),
    ('tnt', 'tnt', 'fuse:2s', 1),
]


def cases(cmd, setup):
    """`LargeFireball.onHit` and `WitherSkull.onHit` run `super.onHit` first, and `ServerPlayer.die` runs inside that
    hurt: the inventory and the experience are in the level when `explode` lists the entities in reach."""
    ops = [{'op': 'second_join'}] + setup(
        '/gamerule keep_inventory false', '/gamerule entity_drops true', '/scoreboard objectives add deaths deathCount',
        '/scoreboard objectives add by_cow minecraft.killed_by:minecraft.cow')
    for keep in (False, True):
        ops += setup(f'/gamerule keep_inventory {str(keep).lower()}') if keep else []
        for n, (name, shot, fields, health) in enumerate(SHOTS[:2] if keep else SHOTS):
            ops += arena(setup, 33111 + n + 20 * keep, player='2.5 216 2.5', second='10.5 210 8.5')
            ops += setup(
                f'/fill 0 {FLOOR} 0 15 {FLOOR} 15 bedrock', '/gamemode spectator Player',
                f'/summon ghast 10.5 210 11.6 {{UUID:{uuid_tag(OWNER)},NoAI:1b,{GHAST}}}' if 'fireball sent back' in name
                else f'/summon cow 2.5 210 13.5 {{UUID:{uuid_tag(OWNER)},NoAI:1b,Health:2f}}',
                '/scoreboard players reset * deaths', '/scoreboard players reset * by_cow',
                *(f'/item replace entity Second hotbar.{slot} with {item} 8' for slot, item in enumerate(ITEMS)),
                '/experience set Second 5 levels',
                f'/attribute Second max_health base set {health}', '/tp Second 10.5 210 8.5',
                f'/summon {shot} {8 if shot != "tnt" else 9}.5 {210.2 if "explosion" in name else 211} 8.5 {{{fields}}}')
            if 'sent back' in name:
                ops += setup(f'/data modify entity @e[type={shot},limit=1] Owner set from entity Player UUID')
            ops.append(tick(3))
            ops += [cmd(f'/execute if entity @e[type={kind}]') for kind in ('item', 'experience_orb', shot)]
            ops += [cmd('/execute if items entity Second container.* *'), cmd('/scoreboard players get Second deaths'),
                    cmd('/scoreboard players get Second by_cow'), cmd(f'/data get entity {mob_uuid(OWNER)} Health')]
            if health < 100:
                ops.append({'op': 'second_respawn'})
    return ops + setup('/scoreboard objectives remove deaths', '/scoreboard objectives remove by_cow',
                       '/gamerule keep_inventory false', '/gamerule entity_drops false') + leave_arena(setup)
