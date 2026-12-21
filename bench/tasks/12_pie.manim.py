from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


def pie_slice(start, end, color):
    return Sector(
        radius=150 / 50,
        start_angle=-end * DEGREES,
        angle=(end - start) * DEGREES,
        arc_center=px(200, 200),
        color=ManimColor(color),
        fill_opacity=1,
        stroke_width=0,
    )


class Task(Scene):
    def construct(self):
        slices = [(-90, 20, '#ef476f'), (20, 110, '#ffd166'), (110, 200, '#06d6a0'), (200, 270, '#118ab2')]
        for start, end, color in slices:
            self.add(pie_slice(start, end, color))
