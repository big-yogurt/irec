# Синтетический стенд YOLO26-pose

Генератор формирует квадратные ECC 200 с помощью Zint. У каждого кадра
свой payload. В разметке четыре угла с видимостью `2`, порядок —
верхний левый, верхний правый, нижний правый, нижний левый до
проективного преобразования. Разделы train, val и test не пересекаются.

Нужны Zint, NumPy, OpenCV, PyTorch, Ultralytics и ONNX. Для контрольного
прогона использованы Python 3.14, Ultralytics 8.4.232, PyTorch 2.15.0 и
ONNX 1.23.2. Установите CPU- или GPU-сборку PyTorch под свою платформу.

Из `detection/`

```sh
python train/generate_dataset.py --out data/ecc200 --count 320 --size 160 --seed 42
python train/train_yolo.py --data data/ecc200/dataset.yaml --weights yolo26n-pose.yaml \
  --epochs 18 --imgsz 160 --batch 16 --workers 0 --device cpu --seed 42 \
  --project runs/dm-detect --name ecc200
python train/export_onnx.py --weights runs/dm-detect/ecc200/weights/best.pt --imgsz 160
```

Экспорт — статический Float32 ONNX, размер входа `1x3x160x160` для этого
запуска, выход `1x525x18`. Сервис также понимает плотный Float32-выход
`1x17xN` с программным подавлением перекрытий по IoU контуров.

Для независимой оценки вызовите
`yolo pose val model=runs/dm-detect/ecc200/weights/best.pt data=data/ecc200/dataset.yaml split=test imgsz=160 device=cpu`.
Для RTSP-демонстрации подайте кадр из `data/ecc200/images/test` в
[эмулятор](https://github.com/Akaki411/RTSP-emu). При TCP включите его
параметр `tcp_interleaved`.

Синтетическая оценка измеряет работу на сгенерированных кадрах. Для
приёмочного эксперимента потребуется отдельная выборка реальных кадров
производственного участка с разметкой и известным содержимым символов.
Публичный [BarBeR](https://ditto.ing.unimore.it/barber/) содержит реальные
фотографии с многоугольной разметкой разных типов штрихкодов, включая
Data Matrix. При формировании отдельной выборки соблюдайте лицензии исходных
поднаборов и фиксируйте происхождение изображений.
