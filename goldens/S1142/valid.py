def band(value):
    def label():
        return "default"

    if value < 0:
        return "low"
    if value > 10:
        return "high"
    return label()
