from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


def hill(base, amplitude, waves, phase, color):
    top = [(x, base - amplitude * np.sin(x / 400 * waves * TAU + phase)) for x in range(0, 401, 10)]
    points = [(0, 400)] + top + [(400, 400)]
    return Polygon(*[px(x, y) for x, y in points], color=color, fill_opacity=1, stroke_width=0)


class Task(Scene):
    def construct(self):
        sky = Rectangle(width=8, height=8, stroke_width=0)
        sky.set_fill([ManimColor('#ffd6a5'), ManimColor('#ff7b54')], opacity=1)
        sky.set_sheen_direction(DOWN)
        self.add(sky)

        steps = 35
        for i in range(steps):
            t = i / steps
            color = interpolate_color(ManimColor('#ffb347'), ManimColor('#fff7d6'), t)
            glow = Circle(radius=70 * (1 - t) / 50, color=color, fill_opacity=1, stroke_width=0).move_to(px(200, 250))
            self.add(glow)

        self.add(hill(290, 25, 1, 0, ManimColor('#7a5c61')))
        self.add(hill(330, 20, 2, 1, ManimColor('#3d2c3e')))
