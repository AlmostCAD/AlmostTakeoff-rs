"""Writes tests/pdf/rules-*.pdf: made-up mechanical sets drawn to put the takeoff engine's rules to work, one rule group
per set, so the Rust readers can be held to the JavaScript engine's reading of each (tools/dump-fixtures.mjs dumps the
JS engine's results beside them). Every name, number, size and tag in them is invented; the text is live Helvetica.

  rules-ducts.pdf   1/4" plan: a VAV box on its casing (controls box and bar), size labels with leaders ending in a dot
                    and in an arrowhead, a transition, mitered and radius elbows, taps, a shoe tap, a runout stopping short
                    of its diffuser, a duct passing under another (dashed), a riser box, a round riser, a rooftop unit's
                    box, pipes (a label, a dashed side), a tag box, damper and access panel tags, keynotes, an existing duct
  rules-tags.pdf    1/8" plan with no air device schedule: bar tags, oval tags, cfm alone, TYP forms, systems by tag
                    letters, an exhaust fan at a duct's end, an inline fan, a louver, refrigerant lines, condensing units,
                    a lined duct; a notes column beside the plan, a key plan, a section at the plan's scale
  rules-sched.pdf   schedules: sections under one head, a tag list row, a head cell drawn into its first row, a list
                    schedule, fan coil / unit heater / dual duct box schedules; a plan with a dual duct box and a wall
                    unit drawn as a box beside its tag

Run: python3 tools/rules-fixtures.py   (needs reportlab)
"""
import math
import os
from reportlab.pdfgen import canvas
from reportlab.pdfbase.pdfmetrics import stringWidth

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, '..', 'tests', 'pdf')
W, H = 2448, 1584  # 34 x 22 in

DUCT, SYM, FINE = 1.2, 0.84, 0.24


class Sheet:
    def __init__(self, c):
        self.c = c

    def pen(self, w, gray=0.0, dash=None):
        c = self.c
        c.setLineWidth(w)
        c.setStrokeGray(gray)
        c.setDash(dash or [])

    def line(self, x1, y1, x2, y2, w=FINE, gray=0.0, dash=None):
        self.pen(w, gray, dash)
        self.c.line(x1, y1, x2, y2)

    def poly(self, pts, w=FINE, closed=False, gray=0.0, dash=None, fill=False):
        self.pen(w, gray, dash)
        p = self.c.beginPath()
        p.moveTo(*pts[0])
        for q in pts[1:]:
            p.lineTo(*q)
        if closed:
            p.close()
        if fill:
            self.c.setFillGray(gray)
        self.c.drawPath(p, stroke=1, fill=1 if fill else 0)

    def rect(self, x, y, w, h, pen=FINE, gray=0.0, dash=None):
        self.poly([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], pen, True, gray, dash)

    def circle(self, cx, cy, r, pen=SYM, n=24, gray=0.0, dash=None):
        self.poly([(cx + r * math.cos(2 * math.pi * i / n), cy + r * math.sin(2 * math.pi * i / n)) for i in range(n)], pen, True, gray, dash)

    def dot(self, x, y, r=1.2):
        self.poly([(x + r * math.cos(2 * math.pi * i / 8), y + r * math.sin(2 * math.pi * i / 8)) for i in range(8)], FINE, True, fill=True)

    def arrow(self, x0, y0, x1, y1, w=FINE):
        """A leader from (x0, y0) to an arrowhead whose tip is (x1, y1)."""
        L = math.hypot(x1 - x0, y1 - y0)
        ux, uy = (x1 - x0) / L, (y1 - y0) / L
        bx, by = x1 - 6 * ux, y1 - 6 * uy
        self.line(x0, y0, bx, by, w)
        self.poly([(bx + 2 * uy, by - 2 * ux), (x1, y1), (bx - 2 * uy, by + 2 * ux)], w, True, fill=True)

    def text(self, s, x, y, size=12.5, rot=0, gray=0.0):
        c = self.c
        c.saveState()
        c.setFillGray(gray)
        c.setFont('Helvetica', size)
        c.translate(x, y)
        if rot:
            c.rotate(rot)
        c.drawString(0, 0, s)
        c.restoreState()

    def ctext(self, s, cx, y, size=12.5):
        self.text(s, cx - stringWidth(s, 'Helvetica', size) / 2, y, size)

    def width(self, s, size=12.5):
        return stringWidth(s, 'Helvetica', size)

    def frame(self, number, title, project='RULES TEST BUILDING'):
        self.rect(90, 54, 2303.5, 1475.5, 2.4)
        self.line(2249.5, 54, 2249.5, 1529.5, 2.4)
        self.text(project, 2262, 900, 14)
        self.text(title, 2262, 860, 11)
        self.text('SHEET', 2262, 110, 7)
        self.text(number, 2268, 66, 25)

    def view_title(self, title, scale, x=330, y=82, mark='1'):
        self.text(title, x, y, 24.9)
        self.text(mark, x - 30, y - 6, 18.9)
        self.text(f'SCALE: {scale}', x, y - 20, 12.5)

    # ducts: d = drawn width in points
    def duct_h(self, x0, x1, yc, d, caps=(False, False), w=DUCT, dash=None):
        self.line(x0, yc - d / 2, x1, yc - d / 2, w, dash=dash)
        self.line(x0, yc + d / 2, x1, yc + d / 2, w, dash=dash)
        if caps[0]:
            self.line(x0, yc - d / 2, x0, yc + d / 2, w)
        if caps[1]:
            self.line(x1, yc - d / 2, x1, yc + d / 2, w)

    def duct_v(self, xc, y0, y1, d, caps=(False, False), w=DUCT, dash=None):
        self.line(xc - d / 2, y0, xc - d / 2, y1, w, dash=dash)
        self.line(xc + d / 2, y0, xc + d / 2, y1, w, dash=dash)
        if caps[0]:
            self.line(xc - d / 2, y0, xc + d / 2, y0, w)
        if caps[1]:
            self.line(xc - d / 2, y1, xc + d / 2, y1, w)

    def diffuser(self, cx, cy, s, x=True, neck=None):
        h = s / 2
        self.rect(cx - h, cy - h, s, s, SYM)
        if x:
            r = (neck or 0) / 2
            for sx, sy in ((1, 1), (1, -1), (-1, 1), (-1, -1)):
                self.line(cx + sx * h, cy + sy * h, cx + sx * r * 0.72, cy + sy * r * 0.72, SYM)
            if neck:
                self.circle(cx, cy, neck / 2, SYM)
        else:
            self.line(cx + h, cy - h, cx - h, cy + h, SYM)

    def diamond(self, letter, cx, cy, r=11, size=12.5):
        self.poly([(cx - r, cy), (cx, cy - r), (cx + r, cy), (cx, cy + r)], FINE, True)
        self.ctext(letter, cx, cy - 4.5, size)

    def table(self, x, ytop, cols, rows, title, rh=22, size=9, title_in=True):
        width = sum(cols)
        y = ytop
        if title_in:
            self.rect(x, y - rh, width, rh, SYM)
            self.text(title, x + 6, y - rh + 7, 10)
            y -= rh
        else:
            self.text(title, x, y + 8, 12)
        for r in rows:
            cx = x
            k = 0
            for cell in r:
                span, text = cell if isinstance(cell, tuple) else (1, cell)
                w = sum(cols[k:k + span])
                self.rect(cx, y - rh, w, rh, 0.48)
                if text:
                    self.text(text, cx + 4, y - rh + 7, size)
                cx += w
                k += span
            y -= rh
        return y


def rules_ducts(path):
    c = canvas.Canvas(path, pagesize=(W, H), pageCompression=1, invariant=1)
    # --- M-001: general notes
    s = Sheet(c)
    s.frame('M-001', 'MECHANICAL - GENERAL NOTES')
    s.text('MECHANICAL GENERAL NOTES', 200, 1400, 18)
    notes = [
        '1. ALL DUCT SIZES SHOWN ARE CLEAR INSIDE DIMENSIONS.',
        '2. PROVIDE 1" THICK DUCT LINER IN ALL SUPPLY DUCTWORK WITHIN 10 FEET OF THE VAV BOX.',
        '3. PROVIDE VOLUME DAMPERS IN ALL RUNOUTS TO DIFFUSERS.',
        '4. COORDINATE ALL DUCT ROUTING WITH THE STRUCTURE.',
    ]
    for i, t in enumerate(notes):
        s.text(t, 220, 1350 - 24 * i, 12)
    c.showPage()

    # --- M-101: the plan at 1/4" = 1'-0" (18 pt a foot: an inch is 1.5 pt)
    s = Sheet(c)
    s.frame('M-101', 'HVAC - FIRST FLOOR PLAN')
    s.view_title('HVAC - FIRST FLOOR PLAN', '1/4" = 1\'-0"')
    I = 1.5
    # the architecture, grey: two rooms over a corridor
    for (x, y, w, h) in [(180, 980, 700, 450), (880, 980, 900, 450), (180, 600, 1600, 380)]:
        s.rect(x, y, w, h, 0.24, gray=0.6)
    for name, num, x, y in [('OFFICE', '110', 500, 1380), ('OPEN OFFICE', '111', 1300, 1380), ('CORRIDOR', '112', 1500, 640)]:
        s.ctext(name, x, y + 13, 9.5)
        s.ctext(num, x, y, 9.5)
    # VAV-1: a 12" round inlet into its casing, the controls box over it with a bar, its tag above
    yc = 900
    s.duct_h(210, 330, yc, 12 * I)
    s.text('12"Ø', 250, yc + 14, 12.5)
    s.rect(330, yc - 22, 66, 44, DUCT)  # casing
    s.line(345, yc - 22, 345, yc + 22, DUCT)
    s.line(381, yc - 22, 381, yc + 22, DUCT)
    s.line(355, yc + 22, 355, yc + 30, DUCT)  # the bar
    s.line(365, yc + 22, 365, yc + 30, DUCT)
    s.rect(345, yc + 30, 30, 22, FINE)  # the controls box
    s.text('VAV-1', 330, yc + 66, 12.5)
    s.line(330, yc + 63, 372, yc + 63, SYM)
    # the supply main 24x14 (36 pt) from the casing to x 1100, a transition to 18x12 (27 pt) to x 1500
    d1, d2 = 24 * I, 18 * I
    s.duct_h(396, 1100, yc, d1)
    s.text('24"x14" SA', 700, yc + d1 / 2 + 5, 12.5)
    s.line(1100, yc - d1 / 2, 1130, yc - d2 / 2, DUCT)
    s.line(1100, yc + d1 / 2, 1130, yc + d2 / 2, DUCT)
    s.line(1100, yc - d1 / 2, 1100, yc + d1 / 2, DUCT)
    s.line(1130, yc - d2 / 2, 1130, yc + d2 / 2, DUCT)
    s.duct_h(1130, 1500, yc, d2)
    # its label off the duct with a leader ending in a dot on the duct
    s.text('18"x12" SA', 1250, 820, 12.5)
    s.line(1290, 832, 1290, yc - d2 / 2, FINE)
    s.dot(1290, yc - d2 / 2)
    # a mitered elbow at x 1500 turning down to a capped end at y 700
    s.line(1500, yc + d2 / 2, 1500 + d2, yc + d2 / 2, DUCT)
    s.line(1500 + d2, yc + d2 / 2, 1500 + d2, 700, DUCT)
    s.line(1500, yc - d2 / 2, 1500, 700, DUCT)
    s.line(1500, yc + d2 / 2, 1500 + d2, yc - d2 / 2, DUCT)  # the miter
    s.line(1500, 700, 1500 + d2, 700, DUCT)  # cap
    # a tap up at x 560: a 10x8 (15 pt) branch to diffuser A (24" face = 36 pt, 8" neck = 12 pt)
    yt = yc + d1 / 2
    s.duct_v(560, yt, 1080, 10 * I)
    s.text('10"x8"', 548, 960, 12.5, rot=90)
    s.diffuser(560, 1098, 36, True, neck=8 * I)
    s.diamond('A', 640, 1150)
    s.line(629, 1150, 578, 1110, FINE)
    s.text('200', 656, 1138, 12.5)
    # a shoe tap at x 760: a 12x8 (18 pt) branch with its shoe flaring to the main's wall
    s.line(751, yt + 10, 740, yt, DUCT)  # the shoe's flare
    s.line(751, yt + 10, 751, 1080, DUCT)
    s.line(769, yt, 769, 1080, DUCT)
    s.text('12"x8"', 790, 980, 12.5, rot=90)
    s.line(784, 1000, 769, 1000, FINE)
    s.dot(769, 1000)
    s.diffuser(760, 1098, 36, True, neck=8 * I)
    s.diamond('A', 840, 1150)
    s.line(829, 1150, 778, 1110, FINE)
    s.text('200', 856, 1138, 12.5)
    # a runout stopping short of its diffuser (the flex is not drawn) at x 960
    s.duct_v(960, yt, 1040, 8 * I, caps=(False, False))
    s.text('8"Ø', 948, 990, 12.5, rot=90)
    s.diffuser(960, 1098, 36, True, neck=8 * I)
    s.diamond('A', 1040, 1150)
    s.text('TYP 2', 1056, 1158, 12.5)
    s.text('180', 1056, 1138, 12.5)
    # a riser box at the end of a branch tapping up at x 1200: a box with an X corner to corner (supply up)
    yt2 = yc + d2 / 2
    s.duct_v(1200, yt2, 1060, 14 * I)
    s.rect(1189.5, 1060, 21, 21, DUCT)
    s.line(1189.5, 1060, 1210.5, 1081, SYM)
    s.line(1189.5, 1081, 1210.5, 1060, SYM)
    s.text('14"x10" SA UP', 1225, 1060, 12.5)
    # a return duct 16x10 (24 pt) running up at x 1380 under the main (its walls dashed across it) to a return grille
    s.duct_v(1380, 640, yc - d2 / 2, 16 * I)
    s.duct_v(1380, yc - d2 / 2, yc + d2 / 2, 16 * I, dash=[3, 2], w=SYM)
    s.duct_v(1380, yc + d2 / 2, 1060, 16 * I, caps=(False, True))
    s.text('16"x10" RA', 1400, 760, 12.5, rot=90)
    s.diffuser(1380, 622, 36, False)
    s.diamond('R', 1450, 600)
    s.line(1439, 600, 1398, 610, FINE)
    s.text('600', 1466, 588, 12.5)
    # a round riser on a branch down from the main at x 1000: the duct pen's ring with the symbols' X
    s.duct_v(1000, 760, yc - d1 / 2, 10 * I)
    s.circle(1000, 752, 7.5, DUCT)
    s.line(994.7, 746.7, 1005.3, 757.3, SYM)
    s.line(994.7, 757.3, 1005.3, 746.7, SYM)
    s.text('10"Ø EA DN', 1015, 740, 12.5)
    # an exhaust branch label pointed at by an arrowhead
    s.text('10"Ø EA', 1040, 800, 12.5)
    s.arrow(1038, 805, 1008, 820)
    # a fire damper and an access panel tagged on the main, a volume damper on the first branch
    s.text('FD', 470, 845, 12.5)
    s.line(480, 857, 480, yc - d1 / 2, FINE)
    s.text('AP', 640, 845, 12.5)
    s.line(650, 857, 650, yc - d1 / 2, FINE)
    s.text('VD', 590, 1030, 12.5)
    s.line(588, 1034, 567.5, 1034, FINE)
    # keynotes: the block and a hexagon tag with its leader to the main
    s.text('KEYNOTES', 1900, 1400, 14)
    s.text('1. CONNECT NEW DUCT TO EXISTING DUCT.', 1900, 1376, 10)
    s.text('2. ROUTE DUCT ABOVE CEILING.', 1900, 1360, 10)
    hx, hy = 900, 800
    s.poly([(hx + 10 * math.cos(math.pi / 3 * i), hy + 10 * math.sin(math.pi / 3 * i)) for i in range(6)], FINE, True)
    s.ctext('2', hx, hy - 4, 10)
    s.line(hx, hy + 10, hx, yc - d1 / 2, FINE)
    # a rooftop unit's box drawn in the duct's pen (86" x 67": 129 x 100.5 pt) with its tag inside, the main's start
    # (its own run beside VAV-1: a 20x12 duct from the unit to a capped end)
    s.rect(220, 640, 129, 100.5, DUCT)
    s.ctext('RTU-1', 284.5, 686, 12.5)
    s.duct_h(349, 560, 690, 20 * I, caps=(False, True))
    s.text('20"x12" OA', 380, 690 + 15 + 5, 12.5)
    # an existing duct, labelled (E)
    s.duct_h(1550, 1760, 1180, 14 * I, caps=(True, True))
    s.text('14"x10" (E)', 1600, 1180 + 10.5 + 5, 12.5)
    # pipes: a double line with a pipe size and service on it, and a double line with one side dashed
    s.duct_h(1560, 1760, 1300, 6, caps=(False, False))
    s.text('2" HWS', 1620, 1310, 10)
    s.line(1560, 1250, 1760, 1250, DUCT)
    s.line(1560, 1257, 1760, 1257, DUCT, dash=[8, 4])
    # a tag box: a closed box holding a room tag
    s.rect(1600, 1020, 45, 20, DUCT)
    s.ctext('A1', 1622.5, 1026, 10)
    c.showPage()

    # --- M-601: schedules
    s = Sheet(c)
    s.frame('M-601', 'MECHANICAL - SCHEDULES')
    s.table(200, 1400, [50, 70, 80, 90, 60, 60, 70, 70], [
        ['TAG', 'MAX CFM', 'SERVICE', 'TYPE', (2, 'SIZE (INCHES)'), 'MANUF', 'MODEL'],
        ['', '', '', '', 'FACE', 'NECK', '', ''],
        ['A', '250', 'SUPPLY', 'DIFFUSER', '24 x 24', '8" DIA', 'ACME', 'SQ-2'],
        ['R', '800', 'RETURN', 'GRILLE', '24 x 24', '22 x 22', 'ACME', 'RG-2'],
    ], 'AIR DEVICE SCHEDULE')
    s.table(200, 1150, [60, 160, 60, 60, 70, 60], [
        ['TAG', 'SPACE SERVED', (2, 'COOLING CFM'), 'INLET SIZE', 'NOTES'],
        ['', '', 'MAX', 'MIN', '', ''],
        ['VAV-1', '110 OFFICE', '1,200', '400', '12', '1-3'],
    ], 'VAV BOX SCHEDULE')
    s.table(900, 1400, [60, 80, 60, 60, 60], [
        ['TAG', 'SERVICE', 'CFM', 'E.S.P. IN. W.G.', 'RPM'],
        ['EF-1', 'EXHAUST', '300', '0.25', '1,200'],
    ], 'EXHAUST FAN SCHEDULE')
    s.table(900, 1250, [60, 90, 60, 70, 60], [
        ['TAG', 'AREA SERVED', 'SUPPLY CFM', 'OA CFM', 'TONS'],
        ['RTU-1', 'BUILDING', '1,200', '300', '5'],
    ], 'ROOFTOP UNIT SCHEDULE')
    c.showPage()
    c.save()


def bar_tag(s, t, cfm, x, y, size=10, to=None):
    """A type over a bar over its cfm (left end x, the type's baseline y); a leader with an arrowhead to `to`."""
    w = max(s.width(t, size), s.width(cfm, size))
    s.text(t, x, y, size)
    s.line(x - 1, y - 3, x + w + 1, y - 3, FINE)
    s.text(cfm, x, y - 3 - size, size)
    if to:
        s.arrow(x - 2, y - 3, to[0], to[1])


def oval_tag(s, t, cfm, x, y, size=10, to=None):
    """A type in a ring of chords (each its own path), its cfm under the ring; a leader from the ring to `to`."""
    w = s.width(t, size)
    cx, cy = x + w / 2, y + 0.35 * size
    rx, ry = w / 2 + 0.6 * size, 0.95 * size
    n = 24
    pts = [(cx + rx * math.cos(2 * math.pi * i / n), cy + ry * math.sin(2 * math.pi * i / n)) for i in range(n + 1)]
    for a, b in zip(pts, pts[1:]):
        s.line(a[0], a[1], b[0], b[1], FINE)
    s.text(t, x, y, size)
    s.ctext(cfm, cx, cy - ry - size, size)
    if to:
        s.arrow(cx - rx, cy, to[0], to[1])


def rules_tags(path):
    c = canvas.Canvas(path, pagesize=(W, H), pageCompression=1, invariant=1)
    # --- M-101: a plan at 1/8" (9 pt a foot: an inch is 0.75 pt), a notes column beside it, a key plan, a section
    s = Sheet(c)
    s.frame('M-102', 'HVAC - SECOND FLOOR DUCTWORK PLAN')
    s.view_title('SECOND FLOOR DUCTWORK PLAN', '1/8" = 1\'-0"')
    I = 0.75
    for (x, y, w, h) in [(250, 950, 1350, 330), (250, 560, 1350, 390)]:
        s.rect(x, y, w, h, 0.24, gray=0.6)
    for name, num, x, y in [('CLASSROOM', '201', 600, 1240), ('CLASSROOM', '202', 1200, 1240), ('CORRIDOR', '203', 900, 600)]:
        s.ctext(name, x, y + 11, 8)
        s.ctext(num, x, y, 8)
    # the supply main 20x12 (15 pt) and its branches up to diffusers (24x24: 18 pt; 8" necks: 6 pt)
    yc, d = 900, 20 * I
    s.duct_h(300, 1500, yc, d, caps=(True, True))
    s.text('20"x12"', 360, yc + d / 2 + 4, 10)
    for x in (500, 700, 900, 1100, 1300):
        s.duct_v(x, yc + d / 2, 1031, 10 * I)
        s.diffuser(x, 1040, 18, True, neck=6)
    bar_tag(s, 'S1-1', '210', 530, 1085, to=(509, 1046))
    oval_tag(s, 'S2', '250', 740, 1085, to=(709, 1046))
    s.text('150', 920, 1062, 10)
    s.text('CFM', 918, 1051, 10)
    bar_tag(s, 'S1-3', '180', 1130, 1085, to=(1109, 1046))
    s.text('TYP. OF 2', 1165, 1085, 10)
    # the return main 16x10 (12 pt) and two grilles under it (one diagonal)
    yr, dr = 700, 16 * I
    s.duct_h(300, 1500, yr, dr, caps=(True, False))
    s.text('16"x10"', 360, yr + dr / 2 + 4, 10)
    for x in (600, 1000):
        s.duct_v(x, 640, yr - dr / 2, 10 * I)
        s.diffuser(x, 631, 18, False)
    bar_tag(s, 'R1-1', '400', 630, 600, to=(609, 625))
    s.text('545 CFM', 1030, 620, 10)
    # an inline return fan at the main's end: its box in the duct's pen, its tag inside; the duct past it
    s.rect(1500, yr - 12, 40, 24, DUCT)
    s.ctext('RF-1', 1520, yr - 4, 8)
    s.duct_h(1540, 1650, yr, dr, caps=(False, True))
    # an exhaust duct ending at its fan's tag (no box drawn): an exhaust grille at its other end
    s.duct_v(1700, 620, 820, 10 * I, caps=(False, True))
    s.diffuser(1700, 611, 18, False)
    s.text('EF-1', 1690, 830, 10)
    s.text('300 CFM', 1690, 819, 10)
    bar_tag(s, 'E1-1', '100', 1730, 600, to=(1709, 605))
    s.text('10"x8"', 1710, 700, 10, rot=90)
    # a side-wall register on the main's side (20x15 face: 15 x 11.25 pt), its face size and type over its cfm
    s.rect(1400, yc + d / 2, 15, 4, SYM)
    s.text('20X15 SR', 1390, 960, 10)
    s.text('1750 CFM', 1390, 949, 10)
    s.text('TYPICAL OF 4', 1390, 938, 10)
    # the notes in a column beside the plan
    s.text('GENERAL NOTES', 1850, 1450, 14)
    for i, t in enumerate(['1. ALL DUCTWORK SHALL BE GALVANIZED STEEL.', '2. SEAL ALL JOINTS.', '3. DUCT SIZES ARE SHEET METAL SIZES.']):
        s.text(t, 1850, 1425 - 16 * i, 9)
    # a key plan with its own scale line
    s.rect(1900, 200, 200, 120, 0.5)
    s.text('KEY PLAN', 1900, 180, 14)
    s.text('SCALE: NTS', 1900, 166, 9)
    # a section drawn at the plan's own scale
    s.rect(1850, 500, 300, 200, 0.5)
    s.duct_h(1860, 2140, 600, d)
    s.text('SECTION A', 1850, 470, 18)
    s.text('SCALE: 1/8" = 1\'-0"', 1850, 455, 10)
    c.showPage()

    # --- M-601: schedules, no air device schedule
    s = Sheet(c)
    s.frame('M-601', 'MECHANICAL - SCHEDULES')
    s.table(900, 1400, [60, 80, 60, 60, 60], [
        ['TAG', 'SERVICE', 'CFM', 'E.S.P. IN. W.G.', 'RPM'],
        ['EF-1', 'EXHAUST', '300', '0.25', '1,200'],
        ['RF-1', 'RETURN', '1,400', '0.50', '1,100'],
    ], 'FAN SCHEDULE')
    c.showPage()
    c.save()


def grid_table(s, x, ytop, cols, rows, title, rh=22, size=9, merge_first=0):
    """A ruled table drawn by its rules (not cell by cell): the title over it, the first column's first `merge_first` + 1
    rows drawn as one cell (no rule between them: a head cell drawn on into the first row)."""
    width = sum(cols)
    n = len(rows)
    s.text(title, x, ytop + 8, 12)
    # the outline and the rules between rows
    s.rect(x, ytop - n * rh, width, n * rh, SYM)
    for k in range(1, n):
        y = ytop - k * rh
        if k <= merge_first:
            s.line(x + cols[0], y, x + width, y, 0.48)
        else:
            s.line(x, y, x + width, y, 0.48)
    cx = x
    for w in cols[:-1]:
        cx += w
        s.line(cx, ytop, cx, ytop - n * rh, 0.48)
    for k, r in enumerate(rows):
        cx = x
        for w, text in zip(cols, r):
            if text:
                s.text(text, cx + 4, ytop - (k + 1) * rh + 7, size)
            cx += w


def rules_sched(path):
    c = canvas.Canvas(path, pagesize=(W, H), pageCompression=1, invariant=1)
    # --- M-601: schedules of every way they are written
    s = Sheet(c)
    s.frame('M-601', 'MECHANICAL - SCHEDULES')
    # an air device schedule as a head table, then its sections as tables of their own under it
    cols = [60, 60, 80, 80, 90]
    s.table(150, 1450, cols, [['No.', 'CFM', 'NECK SIZE', 'FACE SIZE', 'TYPE']], 'AIR DEVICE SCHEDULE')
    y = 1450 - 44 - 30
    for name, rows in [('SUPPLY AIR DEVICE', [['S1', '150', '8"', '24x24', 'LOUVERED'], ['S2', '250', '10"', '24x24', 'LOUVERED']]),
                       ('RETURN AIR DEVICE', [['R1', '400', '22x22', '24x24', 'PERFORATED'], ['R2', '600', '22x10', '24x12', 'EGG CRATE']]),
                       ('EXHAUST AIR DEVICE', [['E1', '100', '10x6', '12x8', 'GRILLE']])]:
        s.text(name, 155, y + 6, 9)
        s.table(150, y, cols, rows, '', title_in=False)
        y -= 22 * len(rows) + 30
    # rooftop units, one row for two units
    s.table(700, 1450, [80, 90, 70, 70, 60], [
        ['TAG', 'AREA SERVED', 'SUPPLY CFM', 'OA CFM', 'TONS'],
        ['RTU-1', 'GYM', '6,000', '1,500', '15'],
        ['RTU-3,4', 'CLASSROOMS', '2,400', '600', '6'],
    ], 'ROOFTOP UNIT SCHEDULE')
    # a VAV box schedule whose ITEM NO. head is drawn on into its first row
    grid_table(s, 700, 1250, [70, 120, 60, 60, 60], [
        ['ITEM NO.', 'SPACE SERVED', 'MAX CFM', 'MIN CFM', 'INLET SIZE'],
        ['VAV-1', '101 OFFICE', '800', '250', '8'],
        ['VAV-2', '102 OFFICE', '1,000', '300', '10'],
    ], 'VAV BOX SCHEDULE', merge_first=1)
    # a dual duct terminal schedule (a hot deck inlet of its own)
    s.table(700, 1080, [70, 70, 80, 80, 70], [
        ['TAG', 'MAX CFM', 'COLD INLET', 'HOT INLET', 'NOTES'],
        ['DDT-1', '900', '10', '8', '1'],
    ], 'DUAL DUCT TERMINAL SCHEDULE')
    # a fan coil schedule written as a list: one column a unit
    s.table(1300, 1450, [120, 70, 70], [
        ['TAG', 'FCU-1', 'FCU-2'],
        ['AREA SERVED', 'LOBBY', 'OFFICE'],
        ['FAN DATA', '', ''],
        ['CFM', '400', '600'],
        ['MOTOR HP', '1/4', '1/3'],
        ['VOLTS', '120', '120'],
    ], 'FAN COIL UNIT SCHEDULE')
    # unit heaters numbered by their tag column's own letters
    s.table(1300, 1250, [70, 80, 60, 60], [
        ['No. UH-X', 'AREA SERVED', 'CFM', 'MBH'],
        ['1', 'STORAGE', '400', '20'],
        ['2', 'MECH ROOM', '600', '30'],
    ], 'UNIT HEATER SCHEDULE')
    # a pressurization unit (an air unit) and a schedule of no known kind that says SCHEDULE
    s.table(1300, 1080, [80, 80, 70], [
        ['TAG', 'SERVICE', 'CFM'],
        ['PU-1', 'STAIR', '3,000'],
    ], 'STAIR PRESSURIZATION UNIT SCHEDULE')
    s.table(150, 900, [90, 120, 80], [
        ['MARK', 'DESCRIPTION', 'SIZE'],
        ['GS—DW', 'GREASE DUCT', '12x12'],
        ['FD-1', 'FIRE DAMPER', '24x12'],
    ], 'DUCT ACCESSORY SCHEDULE')
    c.showPage()

    # --- M-102: a plan whose view title is as big as its scale line, with a lined duct, a louver, refrigerant lines,
    # condensing units side by side, a wall unit beside its tag, a dual duct box
    s = Sheet(c)
    s.frame('M-102', 'MECHANICAL PLAN - SECOND FLOOR')
    s.text('2', 160, 178, 12.6)
    s.text('MECHANICAL DUCTWORK PLAN - LEVEL 2', 190, 176, 12.6)
    s.text('1/4" = 1\'-0"', 192, 162, 12.6)
    I = 1.5
    # a lined 28x14 supply duct (42 pt) with its liner dashed 3 pt inside both walls
    yc, d = 900, 28 * I
    s.duct_h(400, 1100, yc, d, caps=(True, False))
    for off in (-d / 2 + 3, d / 2 - 3):
        s.line(400, yc + off, 1100, yc + off, FINE, gray=0.4, dash=[7, 3])
    s.text('28"x14" SA', 600, yc + d / 2 + 5, 12.5)
    # its branch to a louver drawn as a thin box at the wall, its note's leader ending on it
    s.duct_v(1000, yc + d / 2, 1150, 16 * I)
    s.rect(976, 1150, 48, 9, DUCT)
    s.text('48"x24" LOUVER', 1050, 1200, 10)
    s.line(1048, 1203, 1000, 1158, FINE)
    # refrigerant lines side by side (unsized, ends missing each other), their note
    s.line(300, 600, 900, 600, DUCT)
    s.line(320, 606, 880, 606, DUCT)
    s.text('RS/RL UP TO LEVEL 3', 500, 615, 10)
    # two condensing units side by side on one pad, their tags above
    s.rect(1300, 500, 60, 45, DUCT)
    s.rect(1365, 500, 60, 45, DUCT)
    s.text('ACCU-1A', 1300, 555, 10)
    s.text('ACCU-1B', 1365, 555, 10)
    # a wall unit (a mini split) drawn as a box beside its tag, no leader
    s.rect(1600, 900, 54, 15, DUCT)
    s.text('FCU-1', 1610, 925, 10)
    # a dual duct box: its tag's leader to its casing; cold and hot inlets
    s.duct_h(1500, 1650, 1200, 10 * I, caps=(True, False))
    s.duct_h(1500, 1650, 1240, 8 * I, caps=(True, False))
    s.rect(1650, 1185, 60, 70, DUCT)
    s.duct_h(1710, 1900, 1220, 14 * I, caps=(False, True))
    s.text('DDT-1', 1680, 1300, 12.5)
    s.line(1690, 1297, 1680, 1255, FINE)
    s.text('10"Ø CD', 1520, 1182, 10)
    s.text('8"Ø HD', 1520, 1255, 10)
    c.showPage()
    c.save()


def rules_pens(path):
    c = canvas.Canvas(path, pagesize=(W, H), pageCompression=1, invariant=1)
    # --- M-103: new ductwork in a heavy pen over existing in a light one; the size labels' leaders in a middle pen
    # ending at an arrowhead's base short of the duct; a keynote about a pipe pointing at a double line
    s = Sheet(c)
    s.frame('M-103', 'HVAC - THIRD FLOOR PLAN')
    s.view_title('HVAC - THIRD FLOOR PLAN', '1/4" = 1\'-0"')
    I, NEW, OLD, MID = 1.5, 1.7, 0.72, 0.54
    # existing ductwork (light), long
    s.duct_h(300, 1700, 1300, 24 * I, caps=(True, True), w=OLD)
    s.duct_v(500, 1100, 1282, 12 * I, caps=(True, False), w=OLD)
    s.duct_v(900, 1100, 1282, 12 * I, caps=(True, False), w=OLD)
    # new ductwork (heavy): a main and three branches, each labelled with a leader in the middle pen
    yc, d = 800, 20 * I
    s.duct_h(300, 1600, yc, d, caps=(True, True), w=NEW)
    for k, (x, wi) in enumerate([(500, 12), (800, 10), (1100, 10), (1400, 8)]):
        s.duct_v(x, yc + d / 2, 1000, wi * I, caps=(False, True), w=NEW)
        s.text(f'{wi}"x8" SA', x + 60, 960, 12.5)
        # the leader from the label down and across to an arrowhead whose tip is on the branch's wall
        s.line(x + 58, 964, x + wi * I / 2 + 12, 940, MID)
        tip = (x + wi * I / 2, 934)
        bx, by = tip[0] + 6, tip[1] + 3
        s.line(x + wi * I / 2 + 12, 940, bx, by, MID)
        s.poly([(bx, by + 2), tip, (bx + 1, by - 2.5)], MID, True, fill=True)
    s.text('20"x14" SA', 700, yc + d / 2 + 30, 12.5)
    s.line(698, yc + d / 2 + 34, 660, yc + d / 2 + 6, MID)
    s.poly([(663, yc + d / 2 + 11), (658, yc + d / 2), (667, yc + d / 2 + 8)], MID, True, fill=True)
    # an open-ended duct's cfm and an existing device drawn thin with no tag
    s.duct_v(1600, 600, yc - d / 2, 10 * I, caps=(False, False), w=NEW)
    s.text('12"x10" OA OED', 1620, 640, 12.5)
    s.text('375 CFM', 1620, 625, 12.5)
    s.rect(882, 1060, 36, 36, 0.3)
    s.line(882, 1060, 918, 1096, 0.3)
    # a keynote about a pipe: its hexagon's leader on a double line in the duct's pen
    s.text('KEYNOTES', 1900, 1400, 14)
    s.text('1. REFRIGERANT PIPING UP TO ROOF.', 1900, 1376, 10)
    s.line(300, 500, 700, 500, NEW)
    s.line(300, 509, 700, 509, NEW)
    hx, hy = 760, 560
    s.poly([(hx + 10 * math.cos(math.pi / 3 * i), hy + 10 * math.sin(math.pi / 3 * i)) for i in range(6)], FINE, True)
    s.ctext('1', hx, hy - 4, 10)
    s.line(hx - 10, hy, 600, 509, FINE)
    c.showPage()

    # --- M-104: a roof plan titled at 1/8" whose ducts are drawn at 1/4" (its size labels fit only that)
    s = Sheet(c)
    s.frame('M-104', 'HVAC - ROOF PLAN')
    s.view_title('HVAC - ROOF PLAN', '1/8" = 1\'-0"')
    I = 1.5
    yc = 800
    s.duct_h(300, 1400, yc, 24 * I, caps=(True, True))
    s.text('24"x12" SA', 600, yc + 18 + 5, 12.5)
    s.duct_v(700, yc + 18, 1000, 14 * I, caps=(False, True))
    s.text('14"x10" SA', 712, 920, 12.5, rot=90)
    s.duct_v(1100, yc + 18, 1000, 12 * I, caps=(False, True))
    s.text('12"x8" SA', 1112, 920, 12.5, rot=90)
    c.showPage()
    c.save()


def main():
    os.makedirs(OUT, exist_ok=True)
    rules_ducts(os.path.join(OUT, 'rules-ducts.pdf'))
    rules_tags(os.path.join(OUT, 'rules-tags.pdf'))
    rules_sched(os.path.join(OUT, 'rules-sched.pdf'))
    rules_pens(os.path.join(OUT, 'rules-pens.pdf'))


if __name__ == '__main__':
    main()
