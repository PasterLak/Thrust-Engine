import sys
from PIL import Image, ImageChops

FAR = 24
MOST = 0.001

first, second, output = sys.argv[1:4]
pictures = [Image.open(path).convert("RGB") for path in (first, second)]
if pictures[0].size != pictures[1].size:
    sys.exit(f"sizes differ: {pictures[0].size} {pictures[1].size}")
difference = ImageChops.difference(*pictures).convert("L")
counts = difference.histogram()
total = sum(counts)
if counts[0] == total and len(set(pictures[0].resize((16, 9)).getdata())) == 1:
    sys.exit("both pictures are empty")
mean = sum(value * count for value, count in enumerate(counts)) / total
share = sum(counts[FAR + 1 :]) / total
width, height = pictures[0].size
sheet = Image.new("RGB", (width * 3, height))
for index, picture in enumerate([*pictures, difference.point(lambda value: min(255, value * 6)).convert("RGB")]):
    sheet.paste(picture, (width * index, 0))
sheet.save(output)
print(f"mean {mean:.3f} of 255, {share * 100:.3f} % of the pixels differ by more than {FAR}")
sys.exit(share > MOST)
