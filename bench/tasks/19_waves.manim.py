from manim import *

config.background_color = ManimColor('#caf0f8')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


def band(base, amplitude, wavelength, phase, color):
    top = [(x, base + amplitude * np.sin(x / wavelength * TAU + phase)) for x in range(0, 401, 5)]
    points = [(0, 400)] + top + [(400, 400)]
    return Polygon(*[px(x, y) for x, y in points], color=ManimColor(color), fill_opacity=1, stroke_width=0)


class Task(Scene):
    def construct(self):
        self.add(band(220, 18, 80, 0, '#48cae4'))
        self.add(band(270, 14, 60, 1, '#0096c7'))
        self.add(band(320, 10, 50, 2, '#023e8a'))
