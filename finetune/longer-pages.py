#!/usr/bin/env python3
"""The longer pages of finetune/longer-tasks (docs/FINETUNE.md): a house build log of some 30 KB in
Polish and in English, the facts three of the tasks ask for past its first 12 000 bytes (what a
result holds at most). Run from the checkout's root: python3 finetune/longer-pages.py . — it writes
the notebooks bardzo-dlugie-pl and very-long-en the same each time (a fixed seed) and prints where
each fact is."""
import datetime
import json
import os
import random
import sys

root = sys.argv[1] if len(sys.argv) > 1 else "."
rng = random.Random(20261201)

PL_FILLER = [
    "Ekipa pana Zbyszka murowała ściany {n}. kondygnacji, zeszło {k} palet bloczków.",
    "Kierownik budowy wpisał do dziennika postęp prac; uwagi do zbrojenia wieńca poprawione od ręki.",
    "Dostawa stali zbrojeniowej: {k} ton, rozładunek dźwigiem z hurtowni Stalmet.",
    "Deszcz cały dzień, roboty stały. Przykryliśmy mury folią, sprawdzić odpływ z wykopu.",
    "Spotkanie z architektką panią Olą: przesunięcie okna w kuchni o {k}0 cm, rysunek zamienny do jutra.",
    "Zamówione okna PCV w Oknoplast, termin realizacji {k} tygodni, zaliczka {m} zł.",
    "Geodeta wytyczył narożniki budynku na nowo po korekcie granicy działki.",
    "Wylana ława fundamentowa, beton C20/25 z betoniarni Gral, {k} kursów gruszki.",
    "Hydraulik pan Wiesiek rozprowadził kanalizację pod posadzką, próba szczelności w piątek.",
    "Zakup materiałów w Castoramie: kleje, siatka, narożniki — razem {m} zł.",
    "Sąsiad pożyczył rusztowanie na dwa tygodnie; w zamian pomożemy mu przy płocie.",
    "Więźba dachowa z tartaku w Nowym Mieście: drewno suszone komorowo, impregnacja na miejscu.",
    "Cieśle postawili krokwie nad salonem, jutro jętki i murłata od strony ogrodu.",
    "Tynkarze z firmy Tynk-Bud zrobili {k} pomieszczeń na piętrze, tynk gipsowy maszynowy.",
    "Elektryk położył peszle w ścianach parteru, puszki pod gniazda wg rzutu z zaznaczeniami Kasi.",
    "Odebrane schody betonowe, szalunek zdjęty po {k} dniach, wyglądają równo.",
    "Kasia wybrała płytki do łazienki na piętrze w salonie Ceramika Paradyż, {k} m² z zapasem.",
    "Rachunek za wodę budowlaną: {m} zł za ostatni kwartał.",
    "Ocieplenie ścian styropianem grafitowym 20 cm, ekipa skończyła ścianę północną.",
    "Rynny i rury spustowe z Galeco założone od frontu; tył po weekendzie.",
    "Wywóz gruzu kontenerem 7 m³, {m} zł z podstawieniem.",
    "Kominiarz obejrzał komin systemowy Schiedel, protokół do odbioru.",
    "Bank wypłacił {n}. transzę kredytu po wizycie rzeczoznawcy.",
    "Montaż bramy garażowej Wiśniowski, pilot do niej w szufladzie w biurze budowy.",
]
EN_FILLER = [
    "Steve's bricklayers raised the walls of floor {n}; {k} pallets of blocks used.",
    "The site manager logged progress; the notes on the ring beam's rebar fixed on the spot.",
    "Rebar delivered: {k} tonnes, unloaded by crane from Smith Steel.",
    "Rain all day, no work. Walls covered with sheeting; check the trench drain.",
    "Meeting with Olivia the architect: the kitchen window moves {k}0 cm, revised drawing tomorrow.",
    "Windows ordered from Anglian, lead time {k} weeks, deposit £{m}.",
    "The surveyor set out the building's corners again after the boundary fix.",
    "Strip foundation poured, C20/25 concrete from Hanson, {k} mixer loads.",
    "Bill the plumber laid the drains under the slab; pressure test on Friday.",
    "Materials from B&Q: adhesive, mesh, corner beads — £{m} in all.",
    "The neighbour lent us scaffolding for two weeks; we help with his fence in return.",
    "Roof timbers from the sawmill in Newtown: kiln-dried, treated on site.",
    "Carpenters put up the rafters over the lounge; collar ties and wall plate tomorrow.",
    "Plasterers from Smooth Walls did {k} rooms upstairs, machine-applied gypsum.",
    "The electrician chased conduits in the ground floor walls, back boxes per Kate's marked plan.",
    "Concrete stairs signed off; formwork struck after {k} days, nice and level.",
    "Kate chose tiles for the upstairs bathroom at Topps Tiles, {k} m² with spare.",
    "Site water bill: £{m} for the last quarter.",
    "External insulation, 200 mm graphite EPS: the crew finished the north wall.",
    "Gutters and downpipes fitted at the front; the back after the weekend.",
    "Rubble skip, 8 yards, £{m} with delivery.",
    "The chimney sweep checked the Schiedel flue; certificate for sign-off.",
    "The bank released stage payment {n} after the valuer's visit.",
    "Garage door from Hörmann fitted; its remote is in the site office drawer.",
]

# The facts, each a day of its own: (date, Polish, English).
FACTS = {
    "2026-02-11": ("Energetyka podłączyła prąd do budynku: licznik w skrzynce przy furtce, umowa z Tauronem od marca.",
                   "The grid operator connected the electricity to the house: meter in the box by the gate, contract from March."),
    "2026-04-08": ("Montaż pompy ciepła Panasonic Aquarea 9 kW: jednostka zewnętrzna za garażem, zbiornik w kotłowni.",
                   "Heat pump installed, a Panasonic Aquarea 9 kW: outdoor unit behind the garage, cylinder in the plant room."),
    "2026-04-14": ("Wylewki anhydrytowe na parterze, 6 cm na ogrzewaniu podłogowym; nie wchodzić przez tydzień.",
                   "Screed poured on the ground floor, 60 mm over the underfloor heating; keep off for a week."),
    "2025-10-02": ("Dachówka ceramiczna Röben dostarczona na budowę: 38 400 zł za całość z gąsiorami.",
                   "Roof tiles delivered, clay ones from Marley: £9,600 for the lot with the ridge tiles."),
    "2026-11-18": ("Odbiór końcowy z inspektorem nadzoru: bez uwag. Dostaliśmy klucze i protokół — koniec budowy!",
                   "Final inspection with the building inspector: no remarks. Keys and the certificate handed over — the build is done!"),
}


def entries(filler, lang):
    out = []
    day = datetime.date(2025, 3, 3)
    end = datetime.date(2026, 11, 18)
    fact_days = sorted(datetime.date.fromisoformat(d) for d in FACTS)
    while day < end:
        picked = rng.sample(filler, rng.choice((1, 2, 2)))
        out.append((day, [f.format(n=rng.randint(1, 3), k=rng.randint(2, 9), m=rng.randint(4, 95) * 100) for f in picked]))
        day += datetime.timedelta(days=rng.randint(2, 4))
    for d in fact_days:
        text = FACTS[d.isoformat()][0 if lang == "pl" else 1]
        out = [e for e in out if e[0] != d]
        out.append((d, [text]))
    out.sort()
    # (The screed is what came right after the heat pump: no entry between them. After the last fact
    # nothing: the final inspection is the log's last entry.)
    pump, screed = datetime.date(2026, 4, 8), datetime.date(2026, 4, 14)
    return [e for e in out if e[0] <= end and not pump < e[0] < screed]


def page(title, intro, items):
    lines = [f"# {title}", "", intro, ""]
    for day, bullets in items:
        lines.append(f"## {day.isoformat()}")
        lines.append("")
        for b in bullets:
            lines.append(f"- {b}")
        lines.append("")
    return "\n".join(lines)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


pl = page("Dziennik budowy", "Budowa domu pod Łodzią, od marca 2025. Wpisy od najstarszego; kierownik budowy: pan Henryk.",
          entries(PL_FILLER, "pl"))
en = page("Build log", "Building the house near Leeds, from March 2025. Oldest entry first; site manager: Harry.",
          entries(EN_FILLER, "en"))
nb = os.path.join(root, "finetune", "notebooks")
write(os.path.join(nb, "bardzo-dlugie-pl", "Dziennik budowy.md"), pl)
write(os.path.join(nb, "bardzo-dlugie-pl", "Kontakty.md"),
      "# Kontakty\n\n- Pan Henryk, kierownik budowy: 601 234 567\n- Pani Ola, architektka: 602 345 678\n")
write(os.path.join(nb, "very-long-en", "Build log.md"), en)
write(os.path.join(nb, "very-long-en", "Contacts.md"),
      "# Contacts\n\n- Harry, site manager: 07700 900123\n- Olivia, architect: 07700 900456\n")
for name, text in (("pl", pl), ("en", en)):
    data = text.encode()
    for d, (p, e) in FACTS.items():
        fact = (p if name == "pl" else e)[:30].encode()
        print(name, d, data.find(fact), len(data))
