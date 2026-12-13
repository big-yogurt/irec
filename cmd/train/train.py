import io
from typing import Any, Callable, Literal, Optional

import PIL.Image
import segmentation_models_pytorch as smp
import torch
import pytorch_lightning as pl
from torch import Tensor
from torch.utils.data import DataLoader
from torch.optim import lr_scheduler

if __package__:
    from .adaptive_grid import postprocess
    from .loss import hard_loss
else:
    from adaptive_grid import postprocess
    from loss import hard_loss
from pytorch_lightning.callbacks import RichProgressBar, EarlyStopping
import torchvision.transforms as T
from PIL.Image import Image
from torch.utils.data import Dataset


class DMTrainModel(pl.LightningModule):
    """Segmentation model with epoch-level validation metrics."""

    def __init__(
            self,
            encoder_name: str = "efficientnet-b3",
            loss_fn: Callable[[Tensor, Tensor], Tensor] = hard_loss,
            encoder_weights: Optional[str] = "imagenet",
            unet_version: Literal["unet", "unet++"] = "unet++",
            num_thread: Optional[int] = None
    ):
        super().__init__()
        self.validation_step_outputs: list[Any] = []
        if (num_thread):
            torch.set_num_threads(num_thread)
        architecture = smp.Unet if unet_version == "unet" else smp.UnetPlusPlus
        self.model = architecture(
            encoder_name=encoder_name,
            encoder_weights=encoder_weights,
            in_channels=3,
            classes=1,
            activation=None,
        )
        self.loss_fn = loss_fn

    def forward(self, data: Tensor):
        if data.ndim == 3:
            data = data.unsqueeze(0)
        return self.model(data)

    ## Для pl.LightningModule
    def training_step(self, batch: tuple[Tensor, Tensor], batch_idx: int):
        """
        Процесс обучения сетки, вызывается во время обучения
        """

        assert batch[0].ndim == 4

        # Check that image dimensions are divisible by 32,
        # encoder and decoder connected by `skip connections` and usually encoder have 5 stages of
        # downsampling by factor 2 (2 ^ 5 = 32); e.g. if we have image with shape 65x65 we will have
        # following shapes of features in encoder and decoder: 84, 42, 21, 10, 5 -> 5, 10, 20, 40, 80
        # and we will get an error trying to concat these features
        h, w = batch[0].shape[2:]
        assert h % 32 == 0 and w % 32 == 0

        assert batch[1].ndim == 4

        # Check that mask values in between 0 and 1, NOT 0 and 255 for binary segmentation
        assert batch[1].max() <= 1.0 and batch[1].min() >= 0
        predicted_mask = self.forward(batch[0])
        loss = self.loss_fn(predicted_mask, batch[1])
        return loss

    ## Для pl.LightningModule
    def test_step(self, train_batch: tuple[Tensor, Tensor], batch_idx: int):
        """
        Процесс проверки сетки, вызывается после обучения
        """
        predicted_mask = self.forward(train_batch[0])
        loss = self.loss_fn(predicted_mask, train_batch[1])
        return loss

    ## Для pl.LightningModule
    def validation_step(self, valid_batch: tuple[Tensor, Tensor], batch_idx: int):
        """
        Процесс Валидации сетки, вызывается во время обучения
        """
        predicted_mask = self.forward(valid_batch[0])
        loss = self.loss_fn(predicted_mask, valid_batch[1])

        prob_mask = predicted_mask.sigmoid()
        pred_mask = (prob_mask > 0.5).float()

        tp, fp, fn, tn = smp.metrics.get_stats(
            pred_mask.long(), valid_batch[1].long(), mode="binary"
        )

        out = {
            "loss": loss,
            "size": len(valid_batch[0]),
            "tp": tp,
            "fp": fp,
            "fn": fn,
            "tn": tn,
        }
        self.validation_step_outputs.append(out)
        return out

    ## Для pl.LightningModule
    def on_validation_epoch_end(self) -> None:
        """
        Собираем все метрики с текущего прохода валидации
        """
        outputs = self.validation_step_outputs

        # Объединяем тенсоры для каждого показателя
        tp = torch.cat([x["tp"] for x in outputs])
        fp = torch.cat([x["fp"] for x in outputs])
        fn = torch.cat([x["fn"] for x in outputs])
        tn = torch.cat([x["tn"] for x in outputs])
        # Собираем метрики, методом iou (Коэффициент Жаккара)
        # Метрика проверяет, насколько отличается маска созданная сеткой, и наша оригинальная.

        # Каждая картинка(один шаг) весит одинаково в метрике.
        # Пустые картинки влияют больше на результат этой метрики.
        per_image_iou = smp.metrics.iou_score(
            tp, fp, fn, tn, reduction="micro-imagewise"
        )

        # Каждый пиксель весит одинаково в метрике.
        dataset_iou = smp.metrics.iou_score(tp, fp, fn, tn, reduction="micro")

        self.log_dict({
            "loss": sum(x["loss"] * x["size"] for x in outputs) / sum(x["size"] for x in outputs),
            "micro_acc": dataset_iou,
            "per_image_acc": per_image_iou
        }, on_step=False, on_epoch=True, prog_bar=True, )

        self.validation_step_outputs.clear()

    ## Для pl.LightningModule
    def configure_optimizers(self):
        """
        Параметры оптимизации модели во время её обучения
        """
        optimizer = torch.optim.Adam(self.parameters(), lr=self.lr)
        scheduler = lr_scheduler.CosineAnnealingLR(optimizer, T_max=self.T_MAX, eta_min=1e-5)
        return {
            "optimizer": optimizer,
            "lr_scheduler": {
                "scheduler": scheduler,
                "interval": "step",
                "frequency": 1,
            },
        }

    def start_training(self, epochs: int, batch_size: int, num_workers: int, train_dataset: Dataset,
                       validation_dataset: Dataset, lr: float = 5e-4) -> bool:
        """
        Обучение с остановкой при отсутствии улучшения на валидации.
        """
        self.lr = lr
        self.model.train()
        train_loader = DataLoader(train_dataset, batch_size=batch_size, shuffle=True, num_workers=num_workers)
        val_loader = DataLoader(validation_dataset, batch_size=batch_size, num_workers=num_workers)
        self.T_MAX = epochs * len(train_loader)
        early_stop = EarlyStopping(monitor="loss", patience=7, mode="min")
        trainer = pl.Trainer(max_epochs=epochs, log_every_n_steps=1, callbacks=[early_stop],
                             logger=False, enable_checkpointing=False)
        trainer.fit(self, train_dataloaders=train_loader, val_dataloaders=val_loader)
        return True

    @staticmethod
    def _crop(mask):
        from pathlib import Path
        weights = Path(__file__).with_name("yolo_crop_best.pt")
        if not weights.is_file():
            return None
        if __package__:
            from .yolo_crop import YoloCropModel
        else:
            from yolo_crop import YoloCropModel
        return YoloCropModel(str(weights)).crop(mask)

    def test_metrics(self, dataset: Dataset) -> dict[str, float]:
        """
        Проверка модели на синтетическом датасете, возвращает метрики.
        :return: Метрики модели.
        """
        trainer = pl.Trainer(max_epochs=1, log_every_n_steps=1, callbacks=RichProgressBar(leave=True))
        return trainer.validate(self, dataloaders=DataLoader(dataset, batch_size=32, shuffle=True, num_workers=6, ),
                                verbose=False)[0]

    def test(self):
        """
        Проверка модели
        """
        ## Генерим рандомный экземпляр и сохраняем его.
        if __package__:
            from .synthetic import DMSyntheticDataset
        else:
            from synthetic import DMSyntheticDataset
        synth = DMSyntheticDataset(dataset_len=1)
        data = synth[0]

        input: Image = T.ToPILImage()(data[0])
        target: Image = T.ToPILImage()(data[1])

        with torch.inference_mode():
            self.model.eval()
            logits = self.forward(data[0])

        predicted: Image = T.ToPILImage()(logits.sigmoid().numpy().squeeze())

        input.save("in.png")
        target.save("mask.png")

        predicted = T.ToPILImage()(postprocess(logits.sigmoid().squeeze()))
        predicted.save("out.png")

        cropped = self._crop(logits.sigmoid().squeeze())
        if cropped is not None:
            T.ToPILImage()(cropped).save("cropped.png")
        T.ToPILImage()(postprocess(logits.sigmoid().squeeze())).save("postprocessed.png")

    def test_img(self, img: bytes) -> Image:
        """
        Проверка модели на существующей картинке
        :param img_path: путь к файлу
        :return: Картинка - постобработанное, обрезанное YOLO, предсказание модели
        """
        pic = PIL.Image.open(io.BytesIO(img)).convert("L").convert("RGB").resize((256, 256))
        img = T.ToTensor()(pic)

        self.model.eval()
        with torch.inference_mode():

            logits = self.forward(img)

        pp = postprocess(logits.sigmoid().squeeze())
        predicted = T.ToPILImage()(pp)

        cropped_tmp = self._crop(pp)
        cropped = T.ToPILImage()(cropped_tmp) if cropped_tmp is not None  else predicted

        return cropped

    def save(self, path: str):
        """
        Сохраняем модель в путь.
        """
        self.model.save_pretrained(
            save_directory=path
        )

    def load(self, path: str):
        """
        Загружаем модель из пути.
        """
        self.model = self.model.from_pretrained(path)
