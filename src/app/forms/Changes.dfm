object ChangesFrm: TChangesFrm
  Left = 260
  Top = 200
  BorderStyle = bsDialog
  Caption = '@MB:WhatChanged'
  ClientHeight = 420
  ClientWidth = 600
  Color = clBtnFace
  Font.Charset = DEFAULT_CHARSET
  Font.Color = clWindowText
  Font.Height = -11
  Font.Name = 'MS Sans Serif'
  Font.Style = []
  OldCreateOrder = False
  Position = poScreenCenter
  OnShow = FormShow
  PixelsPerInch = 96
  TextHeight = 13
  object SinceLabel: TLabel
    Left = 12
    Top = 10
    Width = 576
    Height = 13
    AutoSize = False
    Caption = '@MB:ChangedSinceTheProgramStarted'
  end
  object ChangeList: TListBox
    Left = 12
    Top = 30
    Width = 576
    Height = 320
    ItemHeight = 13
    TabOrder = 0
    OnClick = ChangeListClick
    OnDblClick = UndoBtnClick
  end
  object NoteLabel: TLabel
    Left = 12
    Top = 358
    Width = 576
    Height = 13
    AutoSize = False
    Caption = ''
  end
  object UndoBtn: TButton
    Left = 12
    Top = 384
    Width = 150
    Height = 26
    Caption = '@MB:UndoThisChange'
    Enabled = False
    TabOrder = 1
    OnClick = UndoBtnClick
  end
  object UndoAllBtn: TButton
    Left = 170
    Top = 384
    Width = 120
    Height = 26
    Caption = '@MB:UndoAll'
    Enabled = False
    TabOrder = 2
    OnClick = UndoAllBtnClick
  end
  object NowBtn: TButton
    Left = 298
    Top = 384
    Width = 160
    Height = 26
    Caption = '@MB:CompareFromNow'
    TabOrder = 3
    OnClick = NowBtnClick
  end
  object CloseBtn: TButton
    Left = 498
    Top = 384
    Width = 90
    Height = 26
    Caption = '@MB:Close'
    TabOrder = 4
    OnClick = CloseBtnClick
  end
end
