import os
import sys
import random
import argparse
from datetime import datetime

if __package__:
    from . import cli
else:
    import cli


def main():
    cli_flags = cli.parse_cli()
    match cli_flags.command:
        case "train":
            command_train(cli_flags)
        case "test":
            command_test(cli_flags)
        case "syn_test":
            command_syn_test(cli_flags)
        case "gen_ds":
            command_gen_ds(cli_flags)


def command_gen_ds(cli_flags: argparse.Namespace):
    ds_path = cli_flags.path + "/" + datetime.now().strftime("%d%m%y_%H%M%S")
    imgs_path = ds_path + "/imgs"
    masks_path = ds_path + "/masks"
    os.makedirs(imgs_path)
    os.makedirs(masks_path)
    import cv2
    if __package__:
        from . import imggen
    else:
        import imggen
    for i in range(cli_flags.len):
        data_len = random.randint(1, 64)
        data = random.randbytes(data_len)
        img, mask = imggen.gen_img_and_mask(data)
        cv2.imwrite(imgs_path + "/" + str(i) + ".png", img)
        cv2.imwrite(masks_path + "/" + str(i) + ".png", mask)


def command_train(cli_flags: argparse.Namespace):
    if not os.path.isdir(cli_flags.train_ds_path):
        print(f"Файл датасета '{cli_flags.train_ds_path}' не найден")
        sys.exit(1)
    if not os.path.isdir(cli_flags.val_ds_path):
        print(f"Файл датасета '{cli_flags.val_ds_path}' не найден")
        sys.exit(1)
    if __package__:
        from . import train, preloaded
    else:
        import train
        import preloaded
    if os.path.samefile(cli_flags.train_ds_path, cli_flags.val_ds_path):
        raise ValueError("Training and validation directories must differ")
    if min(cli_flags.batch, cli_flags.epoch) < 1 or cli_flags.num_workers < 0:
        raise ValueError("Invalid training parameters")
    if cli_flags.from_scratch and cli_flags.load_nn:
        raise ValueError("Choose either --from-scratch or --load_nn")
    if cli_flags.loss != "hard_loss":
        raise ValueError("Only hard_loss is supported by this command")
    model = train.DMTrainModel(
        encoder_name=cli_flags.encoder,
        encoder_weights=None if cli_flags.from_scratch or cli_flags.load_nn else "imagenet",
    )
    if cli_flags.load_nn is not None:
        model.load(cli_flags.load_nn)
    model.start_training(
        cli_flags.epoch,
        cli_flags.batch,
        cli_flags.num_workers,
        preloaded.DMPreloadedDataset(cli_flags.train_ds_path),
        preloaded.DMPreloadedDataset(cli_flags.val_ds_path),
    )
    model.save(cli_flags.save_nn + "/" +
        datetime.now().strftime("%d%m%y_%H%M%S")
    )


def command_test(cli_flags: argparse.Namespace):
    if __package__:
        from . import train
    else:
        import train
    model = train.DMTrainModel(encoder_weights=None)
    model.load(cli_flags.load_nn)
    model.test_img(open(cli_flags.path_to_image, "rb").read()).save("out.png")


def command_syn_test(cli_flags: argparse.Namespace):
    if __package__:
        from . import train
    else:
        import train
    model = train.DMTrainModel(encoder_weights=None)
    model.load(cli_flags.load_nn)
    model.test()


if __name__ == "__main__":
    main()
