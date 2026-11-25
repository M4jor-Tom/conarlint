def band(value):
    if value < 0:
        return "low"
    if value == 0:
        return "zero"
    if value > 10:
        return "high"
    return "middle"


def slices():
    yield 1
    yield 2
    yield 3
    yield 4
